//! 网络与指标规范化工具：IP 规范化、IP/CIDR 白名单解析与匹配、路径与方法规范化（供指标埋点共用）。
//!
//! 规则来源：`docs/requirements.md` R-20/R-83/R-93/R-105、`docs/architecture.md` §10.1、
//! `docs/config.md` §4.2。所有函数均为纯函数，不进行 DNS、网络或文件 I/O。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use ipnet::{IpNet, Ipv4Net, Ipv6Net};

/// 指标路径规范化后的最大字符数（Unicode 标量个数）；超过部分截断。
pub const NORMALIZED_PATH_MAX_CHARS: usize = 128;

/// 把 IP 地址规范化为稳定文本：IPv4 点分十进制；IPv4-mapped IPv6（`::ffff:a.b.c.d`）转换为
/// IPv4 点分十进制；其余 IPv6 使用 RFC 5952 压缩小写形式（如 `::1`、`2001:db8::1`）。
///
/// 该规范化结果用作 `bans.json` 的 `ip` 键、`GET /api/bans` 的 IP 文本与日志/指标中的来源 IP。
pub fn normalize_ip(ip: IpAddr) -> String {
    match canonical_ip(ip) {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => v6.to_string(),
    }
}

/// 把 IPv4-mapped IPv6 折叠为 IPv4，其余地址保持不变。
///
/// 注意只折叠 `::ffff:0:0/96`（[`Ipv6Addr::to_ipv4_mapped`]），不把已废弃的 IPv4-compatible
/// 地址（`::a.b.c.d`）误当作 IPv4。
fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
    }
}

/// 白名单中的一条有效项：`text` 是规范化（trim、去重）后保留的原始文本，`network` 是用于匹配的
/// 网络（IPv4-mapped 的 IPv6 地址/网络会被折叠为对应的 IPv4 网络）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhitelistEntry {
    /// 输入项去除首尾空白后的原文（保留大小写与 CIDR 写法，不重写为网络地址）。
    pub text: String,
    /// 用于匹配的 IP 网络（单个 IP 解析为 `/32` 或 `/128`）。
    pub network: IpNet,
}

/// 解析并规范化后的白名单（保持首次出现的顺序，已去除空白项、`#` 注释项与重复项）。
///
/// 空列表表示默认拒绝（不放行任何来源）；需要放行全部时显式配置通配项（如
/// `0.0.0.0/0`、`::/0` 或单独的 `0.0.0.0` / `::`）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedWhitelist {
    /// 有效条目（按首次出现顺序，`text` 去重）。
    pub entries: Vec<WhitelistEntry>,
}

impl ParsedWhitelist {
    /// 是否没有任何有效条目（等价于默认拒绝、不放行任何来源）。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 规范化后的条目文本（trim、去重后保留首次出现的原文与顺序），用于存入 `ipWhitelist` 与 API 回显。
    pub fn normalized_strings(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|entry| entry.text.clone())
            .collect()
    }

    /// 判断来源 IP 是否命中白名单；空列表返回 `false`（默认拒绝）。
    pub fn allows(&self, ip: IpAddr) -> bool {
        whitelist_allows(self, ip)
    }
}

/// 解析并规范化 `ipWhitelist`：逐项 trim；丢弃空串与 `#` 开头的注释项；每项必须是单个 IP 或
/// CIDR（IPv4 前缀 0–32，IPv6 前缀 0–128；不允许逗号拼接多个网络）；合法项保留 trim 后的原文；
/// 重复项只保留首次出现。任何一项非法即返回带该项文本的错误消息。
pub fn parse_whitelist(raw_entries: &[String]) -> Result<ParsedWhitelist, String> {
    let mut parsed = ParsedWhitelist::default();
    for raw in raw_entries {
        let text = raw.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let network = parse_whitelist_network(text)
            .map_err(|reason| format!("无效的 IP/CIDR 白名单项 {text:?}：{reason}"))?;
        if parsed.entries.iter().any(|entry| entry.text == text) {
            continue;
        }
        parsed.entries.push(WhitelistEntry {
            text: text.to_owned(),
            network,
        });
    }
    Ok(parsed)
}

/// 解析单个白名单项为用于匹配的网络；单 IP 转为 `/32` 或 `/128`，CIDR 要求前缀合法。
fn parse_whitelist_network(text: &str) -> Result<IpNet, String> {
    match text.split_once('/') {
        None => {
            // 裸的通配地址 `0.0.0.0` / `::` 按“允许该地址族全部来源”处理，方便显式放行全部。
            if text == "0.0.0.0" {
                return Ipv4Net::new(Ipv4Addr::UNSPECIFIED, 0)
                    .map(IpNet::V4)
                    .map_err(|error| error.to_string());
            }
            if text == "::" {
                return Ipv6Net::new(Ipv6Addr::UNSPECIFIED, 0)
                    .map(IpNet::V6)
                    .map_err(|error| error.to_string());
            }
            let ip: IpAddr = text.parse().map_err(|_| "不是合法的 IP 地址".to_owned())?;
            match canonical_ip(ip) {
                IpAddr::V4(v4) => Ipv4Net::new(v4, 32)
                    .map(IpNet::V4)
                    .map_err(|error| error.to_string()),
                IpAddr::V6(v6) => Ipv6Net::new(v6, 128)
                    .map(IpNet::V6)
                    .map_err(|error| error.to_string()),
            }
        }
        Some((address, prefix_text)) => {
            if prefix_text.is_empty() || !prefix_text.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err("CIDR 前缀必须是 0–32（IPv4）或 0–128（IPv6）的十进制整数".to_owned());
            }
            let prefix: u16 = prefix_text
                .parse()
                .map_err(|_| "CIDR 前缀数值过大".to_owned())?;
            match address.parse::<IpAddr>() {
                Ok(IpAddr::V4(v4)) => {
                    if prefix > 32 {
                        return Err("IPv4 CIDR 前缀必须在 0–32 之间".to_owned());
                    }
                    // ipnet 的 `Ipv4Net::new` 接受带主机位的地址并按前缀归约到网络地址；
                    // 保留用户原始文本（例如 `10.1.2.3/8`）由 `WhitelistEntry.text` 负责。
                    let prefix =
                        u8::try_from(prefix).map_err(|_| "IPv4 CIDR 前缀超出范围".to_owned())?;
                    Ipv4Net::new(v4, prefix)
                        .map(IpNet::V4)
                        .map_err(|_| "无效的 IPv4 CIDR".to_owned())
                }
                Ok(IpAddr::V6(v6)) => {
                    if prefix > 128 {
                        return Err("IPv6 CIDR 前缀必须在 0–128 之间".to_owned());
                    }
                    let prefix =
                        u8::try_from(prefix).map_err(|_| "IPv6 CIDR 前缀超出范围".to_owned())?;
                    let network =
                        Ipv6Net::new(v6, prefix).map_err(|_| "无效的 IPv6 CIDR".to_owned())?;
                    Ok(canonicalize_ipv6_network(network))
                }
                Err(_) => Err("CIDR 中的地址部分不是合法的 IP 地址".to_owned()),
            }
        }
    }
}

/// 把 IPv4-mapped IPv6 网络（前缀 ≥ 96 且网络地址落在 `::ffff:0:0/96` 内）折叠为对应的 IPv4 网络，
/// 使 `::ffff:127.0.0.0/104` 与规范化后的来源 IPv4 地址可以在同一族内匹配。
fn canonicalize_ipv6_network(network: Ipv6Net) -> IpNet {
    let prefix_len = network.prefix_len();
    if prefix_len >= 96 {
        if let Some(mapped) = network.network().to_ipv4_mapped() {
            if let Ok(v4_network) = Ipv4Net::new(mapped, prefix_len - 96) {
                return IpNet::V4(v4_network);
            }
        }
    }
    IpNet::V6(network)
}

/// 判断来源 IP 是否被白名单放行：白名单为空时默认拒绝（不放行任何来源）；否则来源 IP 先按
/// [`normalize_ip`] 规则规范化（IPv4-mapped → IPv4），再与任一有效项做同地址族的前缀匹配。
/// 需要显式放行全部时配置 `0.0.0.0/0`（IPv4）/`::/0`（IPv6），或裸 `0.0.0.0` / `::`。
pub fn whitelist_allows(whitelist: &ParsedWhitelist, ip: IpAddr) -> bool {
    if whitelist.entries.is_empty() {
        return false;
    }
    let candidate = canonical_ip(ip);
    whitelist
        .entries
        .iter()
        .any(|entry| match (entry.network, candidate) {
            (IpNet::V4(network), IpAddr::V4(address)) => network.contains(&address),
            (IpNet::V6(network), IpAddr::V6(address)) => network.contains(&address),
            _ => false,
        })
}

/// 指标路径规范化（`docs/requirements.md` R-105、`docs/architecture.md` §10.1）。
///
/// 规则：
/// - 查询串（第一个 `?` 及其后内容）不参与；空路径（含仅查询串）规范化为 `/`；
/// - 按 `/` 分段，段非空且全部为 ASCII 数字时整段替换为 `#`（如 `/users/123` → `/users/#`）；
/// - 其它段中的 ASCII 控制字符（`< 0x20` 或 `0x7F`）逐个替换为 `?`；
/// - 百分号编码原样保留，不做解码；
/// - 结果超过 128 个字符时按字符边界截断到 128 个字符。
///
/// ```
/// use httpx_types::normalize_path;
///
/// assert_eq!(normalize_path("/users/123"), "/users/#");
/// assert_eq!(normalize_path("/users/abc"), "/users/abc");
/// assert_eq!(normalize_path("/items/42?x=1"), "/items/#");
/// assert_eq!(normalize_path(""), "/");
/// ```
pub fn normalize_path(path: &str) -> String {
    let without_query = path.split_once('?').map_or(path, |(before, _)| before);
    if without_query.is_empty() {
        return "/".to_owned();
    }

    let mut normalized = String::with_capacity(without_query.len());
    for (index, segment) in without_query.split('/').enumerate() {
        if index > 0 {
            normalized.push('/');
        }
        if !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()) {
            normalized.push('#');
        } else if segment.bytes().any(|byte| byte < 0x20 || byte == 0x7F) {
            // 仅替换 ASCII 控制字符本身，保留同段其余字符。
            normalized.extend(
                segment
                    .chars()
                    .map(|ch| if ch.is_ascii_control() { '?' } else { ch }),
            );
        } else {
            normalized.push_str(segment);
        }
    }

    if normalized.chars().count() > NORMALIZED_PATH_MAX_CHARS {
        normalized.chars().take(NORMALIZED_PATH_MAX_CHARS).collect()
    } else {
        normalized
    }
}

/// 指标方法规范化：9 个标准方法（`GET/POST/PUT/DELETE/PATCH/HEAD/OPTIONS/TRACE/CONNECT`）按大写
/// 精确匹配并原样返回，其余一律归为 `OTHER`（小写 `get`、未知方法 `BREW` 均为 `OTHER`）。
pub fn normalize_method(method: &str) -> &'static str {
    match method {
        "GET" => "GET",
        "POST" => "POST",
        "PUT" => "PUT",
        "DELETE" => "DELETE",
        "PATCH" => "PATCH",
        "HEAD" => "HEAD",
        "OPTIONS" => "OPTIONS",
        "TRACE" => "TRACE",
        "CONNECT" => "CONNECT",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(entries: &[&str]) -> ParsedWhitelist {
        let owned: Vec<String> = entries.iter().map(|entry| (*entry).to_owned()).collect();
        parse_whitelist(&owned).expect("whitelist should parse")
    }

    #[test]
    fn normalize_ip_folds_mapped_ipv4_and_canonicalizes_ipv6() {
        assert_eq!(normalize_ip("127.0.0.1".parse().expect("ip")), "127.0.0.1");
        assert_eq!(
            normalize_ip("::ffff:127.0.0.1".parse().expect("ip")),
            "127.0.0.1"
        );
        assert_eq!(
            normalize_ip("::FFFF:7F00:1".parse().expect("ip")),
            "127.0.0.1"
        );
        assert_eq!(
            normalize_ip("::ffff:10.20.30.40".parse().expect("ip")),
            "10.20.30.40"
        );
        assert_eq!(normalize_ip("::1".parse().expect("ip")), "::1");
        assert_eq!(normalize_ip("0:0:0:0:0:0:0:1".parse().expect("ip")), "::1");
        assert_eq!(
            normalize_ip(
                "2001:0DB8:0000:0000:0000:0000:0000:0001"
                    .parse()
                    .expect("ip")
            ),
            "2001:db8::1"
        );
        assert_eq!(
            normalize_ip("2001:db8::1".parse().expect("ip")),
            "2001:db8::1"
        );
        assert_eq!(normalize_ip("::".parse().expect("ip")), "::");
        // 已废弃的 IPv4-compatible 表示不折叠为 IPv4（仍以 IPv6 文本输出且不等于点分 IPv4）。
        let compatible = normalize_ip("::127.0.0.1".parse().expect("ip"));
        assert_ne!(compatible, "127.0.0.1");
        assert!(compatible.contains(':'));
    }

    #[test]
    fn parse_whitelist_trims_drops_comments_and_blanks_and_dedupes_preserving_order() {
        let entries = [
            " 10.0.0.0/8 ".to_owned(),
            "127.0.0.1".to_owned(),
            "# 本地注释".to_owned(),
            String::new(),
            "   ".to_owned(),
            "::1".to_owned(),
            "127.0.0.1".to_owned(),
            "#another".to_owned(),
        ];
        let whitelist = parse_whitelist(&entries).expect("valid whitelist");
        assert_eq!(
            whitelist.normalized_strings(),
            vec!["10.0.0.0/8", "127.0.0.1", "::1"]
        );
        assert_eq!(whitelist.entries.len(), 3);
        assert!(!whitelist.is_empty());
    }

    #[test]
    fn parse_whitelist_keeps_original_text_for_valid_entries() {
        let whitelist = parsed(&[
            "10.1.2.3/8",
            "2001:DB8::/32",
            "::ffff:127.0.0.1",
            " ::ffff:10.0.0.0/104 ",
        ]);
        assert_eq!(
            whitelist.normalized_strings(),
            vec![
                "10.1.2.3/8",
                "2001:DB8::/32",
                "::ffff:127.0.0.1",
                "::ffff:10.0.0.0/104"
            ]
        );
        // 10.1.2.3/8 按 10.0.0.0/8 匹配；mapped 项按 IPv4 匹配。
        assert!(whitelist_allows(
            &whitelist,
            "10.9.8.7".parse().expect("ip")
        ));
        assert!(!whitelist_allows(
            &whitelist,
            "11.0.0.1".parse().expect("ip")
        ));
        assert!(whitelist_allows(
            &whitelist,
            "127.0.0.1".parse().expect("ip")
        ));
        assert!(whitelist_allows(
            &whitelist,
            "::ffff:127.0.0.1".parse().expect("ip")
        ));
        assert!(whitelist_allows(
            &whitelist,
            "10.1.2.200".parse().expect("ip")
        ));
        assert!(whitelist_allows(
            &whitelist,
            "2001:db8::dead".parse().expect("ip")
        ));
        assert!(!whitelist_allows(
            &whitelist,
            "2001:db9::1".parse().expect("ip")
        ));
    }

    #[test]
    fn parse_whitelist_rejects_invalid_entries() {
        let invalid = [
            "10.0.0.0/99",
            "not-an-ip",
            "127.0.0.1/33",
            "127.0.0.1,10.0.0.0/8",
            "2001:db8::/129",
            "127.0.0.1/",
            "::g",
            "10.0.0.0/8 extra",
            "10.0.0.0/-1",
            "10.0.0.0/+8",
        ];
        for entry in invalid {
            let result = parse_whitelist(&[entry.to_owned()]);
            assert!(result.is_err(), "{entry:?} must be rejected");
            let message = result.expect_err("invalid entry");
            assert!(
                message.contains("ipWhitelist")
                    || message.contains(entry.trim())
                    || message.contains("CIDR")
                    || message.contains("IP"),
                "{message}"
            );
        }
        // 一个合法项加一个非法项，整体失败。
        let mixed = parse_whitelist(&["127.0.0.1".to_owned(), "10.0.0.0/99".to_owned()]);
        assert!(mixed.is_err());
    }

    #[test]
    fn empty_whitelist_denies_all_and_specific_entries_filter_by_family() {
        let empty = parsed(&["# only comment", "", "   "]);
        assert!(empty.is_empty());
        assert_eq!(empty.normalized_strings(), Vec::<String>::new());
        assert!(!whitelist_allows(&empty, "127.0.0.1".parse().expect("ip")));
        assert!(!empty.allows("::1".parse().expect("ip")));
        assert!(!whitelist_allows(
            &empty,
            "203.0.113.9".parse().expect("ip")
        ));

        // 显式通配：裸 0.0.0.0 / :: 以及 /0 CIDR 放行对应地址族全部来源。
        let wildcard_v4 = parsed(&["0.0.0.0"]);
        assert!(wildcard_v4.allows("203.0.113.9".parse().expect("ip")));
        assert!(!wildcard_v4.allows("::1".parse().expect("ip")));
        let wildcard_v6 = parsed(&["::"]);
        assert!(wildcard_v6.allows("::1".parse().expect("ip")));
        assert!(!wildcard_v6.allows("127.0.0.1".parse().expect("ip")));
        let all = parsed(&["0.0.0.0/0", "::/0"]);
        assert!(all.allows("203.0.113.9".parse().expect("ip")));
        assert!(all.allows("2001:db8::1".parse().expect("ip")));

        let only_v6 = parsed(&["::1", "2001:db8::/32"]);
        assert!(only_v6.allows("::1".parse().expect("ip")));
        assert!(only_v6.allows("2001:db8:1::2".parse().expect("ip")));
        assert!(!only_v6.allows("127.0.0.1".parse().expect("ip")));
        assert!(!only_v6.allows("::2".parse().expect("ip")));

        let v4 = parsed(&["127.0.0.0/8"]);
        assert!(v4.allows("127.0.0.1".parse().expect("ip")));
        assert!(
            v4.allows("::ffff:127.0.0.1".parse().expect("ip")),
            "mapped source normalizes to IPv4"
        );
        assert!(v4.allows("127.0.0.2".parse().expect("ip")));
        assert!(!v4.allows("::1".parse().expect("ip")));

        let exact = parsed(&["127.0.0.2"]);
        assert!(!exact.allows("127.0.0.1".parse().expect("ip")));
    }

    #[test]
    fn normalize_path_matches_contract_examples() {
        assert_eq!(normalize_path(""), "/");
        assert_eq!(normalize_path("?x=1"), "/");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path("/users/123"), "/users/#");
        assert_eq!(normalize_path("/users/456"), "/users/#");
        assert_eq!(normalize_path("/users/abc"), "/users/abc");
        assert_eq!(normalize_path("/items/42?x=1"), "/items/#");
        assert_eq!(normalize_path("/users/123/"), "/users/#/");
        assert_eq!(
            normalize_path("/v1/orders/00042/items/7"),
            "/v1/orders/#/items/#"
        );
        assert_eq!(normalize_path("/a//12/"), "/a//#/");
        assert_eq!(
            normalize_path("/users/123456789012345678901234567890"),
            "/users/#"
        );
        assert_eq!(normalize_path("/users/123abc"), "/users/123abc");
        assert_eq!(
            normalize_path("/files/%E4%B8%AD%E6%96%87/123"),
            "/files/%E4%B8%AD%E6%96%87/#"
        );
        assert_eq!(normalize_path("/a/b?raw=1/2/3"), "/a/b");
        assert_eq!(normalize_path("/a#fragment/1"), "/a#fragment/#");
    }

    #[test]
    fn normalize_path_replaces_control_characters_and_truncates_to_128_chars() {
        assert_eq!(normalize_path("/a/b\u{0001}c/d"), "/a/b?c/d");
        assert_eq!(normalize_path("/a/\u{007f}\u{001f}/b"), "/a/??/b");
        assert_eq!(normalize_path("/a/\t/x"), "/a/?/x");
        // 控制字符使该段不再被当作纯数字段。
        assert_eq!(normalize_path("/users/12\u{0007}3"), "/users/12?3");

        let long = format!("/{}", "a".repeat(300));
        let normalized = normalize_path(&long);
        assert_eq!(normalized.chars().count(), NORMALIZED_PATH_MAX_CHARS);
        assert_eq!(normalized, format!("/{}", "a".repeat(127)));
        // 截断按字符边界进行，多字节字符不会被撕裂。
        let unicode_long = format!("/{}", "中".repeat(200));
        let normalized = normalize_path(&unicode_long);
        assert_eq!(normalized.chars().count(), NORMALIZED_PATH_MAX_CHARS);
        assert!(normalized.starts_with("/中中"));
    }

    #[test]
    fn normalize_method_only_keeps_nine_standard_methods() {
        for method in [
            "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT",
        ] {
            assert_eq!(normalize_method(method), method);
        }
        for other in ["get", "BREW", "", "PROPFIND", " GET", "GET "] {
            assert_eq!(normalize_method(other), "OTHER", "{other:?}");
        }
    }
}
