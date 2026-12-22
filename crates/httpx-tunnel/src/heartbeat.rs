//! 认证后心跳节拍的随机化与超时辅助（HPX3 wire 格式不变）。
//!
//! 设计目标：避免“固定周期、固定相位、精确零载荷小包”的心跳节拍形成明显的周期信标特征。
//! 规则：
//! - 每次发送后，下一次发送间隔取 `base × uniform(0.5, 1.5)`（`base = heartbeatIntervalSeconds`）；
//! - 连接建立后的首个相位同样在 `[0.5, 1.5] × base` 内随机，两端各自独立；
//! - 只在**空闲**时发送：到达计划时刻时，若本端在最近一个间隔内已发送过任意帧（数据/控制/心跳），
//!   则跳过本次心跳并重新随机下一间隔；业务繁忙时不会夹杂固定小包；
//! - 对端死亡判定：超过 `3 × base`（+ 调度宽限）未收到任何入站帧；最大心跳间隔（含跳过一次的
//!   最坏情况）约为 `2 × base`，因此 `3 × base` 留有余量，同时兼容旧实现（固定 `base` 发送）。
//!
//! 协议字段 `heartbeatIntervalSeconds` 语义不变（仍为基准周期）。

use std::time::Duration;

use rand::Rng;

/// 心跳发送间隔随机因子的下界（`base × 0.5`）。
pub(crate) const HEARTBEAT_MIN_FACTOR: f64 = 0.5;
/// 心跳发送间隔随机因子的上界（`base × 1.5`）。
pub(crate) const HEARTBEAT_MAX_FACTOR: f64 = 1.5;
/// 对端死亡判定的基准倍数（`3 × heartbeatIntervalSeconds`）。
pub(crate) const HEARTBEAT_DEATH_MULTIPLIER: u32 = 3;
/// 调度/写入时间抖动宽限（避免读到刚写完上一帧就被误判为“最近发送过”）。
pub(crate) const HEARTBEAT_GRACE: Duration = Duration::from_millis(100);

/// 给定 `[0.0, 1.0]` 采样值映射到 `[0.5, 1.5] × base`（便于纯函数单测边界）。
pub(crate) fn heartbeat_gap_from_unit(base: Duration, unit: f64) -> Duration {
    let clamped = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let factor = HEARTBEAT_MIN_FACTOR + (HEARTBEAT_MAX_FACTOR - HEARTBEAT_MIN_FACTOR) * clamped;
    let millis = (base.as_secs_f64() * 1000.0 * factor).round() as u64;
    Duration::from_millis(millis.max(1))
}

/// 生成一次随机心跳间隔：`base × uniform(0.5, 1.5)`。
pub(crate) fn random_heartbeat_gap(base: Duration) -> Duration {
    let mut rng = rand::rng();
    let unit: f64 = rng.random_range(0.0..=1.0);
    heartbeat_gap_from_unit(base, unit)
}

/// 对端死亡判定超时：`3 × base + 宽限`。
pub(crate) fn heartbeat_death_timeout(base: Duration) -> Duration {
    base * HEARTBEAT_DEATH_MULTIPLIER + HEARTBEAT_GRACE
}

/// 到达计划心跳时刻时是否真的需要发送：仅当本端在最近一个间隔内未发送过任意帧（空闲）才发。
///
/// `last_tx_elapsed` 为距本端最近一次成功写出任意帧的时间；`gap` 为本次计划间隔。
/// 加 `HEARTBEAT_GRACE` 容差，避免上一帧心跳写出比调度时刻晚几毫秒被误判成“近期有发送”。
pub(crate) fn heartbeat_is_due(last_tx_elapsed: Duration, gap: Duration) -> bool {
    last_tx_elapsed + HEARTBEAT_GRACE >= gap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_maps_unit_into_half_to_one_and_half_base() {
        let base = Duration::from_secs(30);
        assert_eq!(
            heartbeat_gap_from_unit(base, 0.0),
            Duration::from_millis(15_000)
        );
        assert_eq!(
            heartbeat_gap_from_unit(base, 0.5),
            Duration::from_millis(30_000)
        );
        assert_eq!(
            heartbeat_gap_from_unit(base, 1.0),
            Duration::from_millis(45_000)
        );
        // 越界输入被夹到 [0.5, 1.5]×base。
        assert_eq!(
            heartbeat_gap_from_unit(base, -1.0),
            Duration::from_millis(15_000)
        );
        assert_eq!(
            heartbeat_gap_from_unit(base, 9.0),
            Duration::from_millis(45_000)
        );
    }

    #[test]
    fn random_gap_stays_within_bounds_and_varies() {
        let base = Duration::from_secs(1);
        let mut min_gap = Duration::MAX;
        let mut max_gap = Duration::ZERO;
        for _ in 0..128 {
            let gap = random_heartbeat_gap(base);
            assert!(gap >= Duration::from_millis(500), "{gap:?}");
            assert!(gap <= Duration::from_millis(1500), "{gap:?}");
            min_gap = min_gap.min(gap);
            max_gap = max_gap.max(gap);
        }
        assert!(min_gap < max_gap, "random gap must vary between calls");
    }

    #[test]
    fn death_timeout_is_three_intervals_plus_grace() {
        assert_eq!(
            heartbeat_death_timeout(Duration::from_secs(1)),
            Duration::from_millis(3100)
        );
        assert_eq!(
            heartbeat_death_timeout(Duration::from_secs(30)),
            Duration::from_millis(90_100)
        );
    }

    #[test]
    fn heartbeat_is_only_due_when_idle_for_gap() {
        let gap = Duration::from_secs(30);
        // 刚有数据帧写出：空闲时间远小于间隔 → 跳过心跳。
        assert!(!heartbeat_is_due(Duration::from_secs(1), gap));
        // 上一帧心跳刚在调度时刻后写出（宽限内）→ 仍视为到期，避免误跳。
        assert!(heartbeat_is_due(Duration::from_millis(29_950), gap));
        // 空闲超过间隔 → 发送心跳。
        assert!(heartbeat_is_due(Duration::from_secs(31), gap));
    }
}
