//! HPX3 认证后阶段使用的 zstd 双向流式包装。
//!
//! 每条方向各是一条连续 zstd 流（protocol.md §9）：发送侧每次写完一个完整 HPX3 帧后调用
//! [`ZstdWriter::write_frame`]，它在写入全部未压缩字节后立即 `flush`（zstd 同步刷新，不结束
//! zstd 帧），使对端无需 EOF 或累积更多数据即可增量解出该帧；接收侧 [`ZstdReader`] 对
//! 任意分块的字节流式解码，不假设一次 read 等于一个 HPX3 帧。
//!
//! 实现使用 `async-compression` 的 tokio zstd 编解码器（`ZstdEncoder<W>` 的 `poll_flush`
//! 调用 zstd flush；`ZstdDecoder<BufReader<R>>` 增量解码）。若未来升级破坏该刷新语义，
//! `zstd_stream.rs` 的测试会立即失败，届时按 WBS 回退到 `zstd` crate 专用线程实现。

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use async_compression::tokio::bufread::ZstdDecoder;
use async_compression::tokio::write::ZstdEncoder;
use async_compression::Level;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf};

/// HPX3 认证后阶段的同步刷新 zstd 写入器（包装底层 `AsyncWrite`，通常为 TLS 写半部或 duplex）。
pub struct ZstdWriter<W> {
    encoder: ZstdEncoder<W>,
}

impl<W: AsyncWrite + Unpin> ZstdWriter<W> {
    /// 以 `level`（1..=22，来自 `SERVER_AUTH_OK.compressionLevel`）创建写入器。
    ///
    /// `level` 由协议消息层校验；此处原样传给 zstd（无效级别由 zstd 编解码器报 I/O 错误）。
    pub fn new(inner: W, level: i32) -> Self {
        Self {
            encoder: ZstdEncoder::with_quality(inner, Level::Precise(level)),
        }
    }

    /// 写入一个完整帧（已含 10 字节头与 payload）并立即 flush，使其对端立即可解码。
    ///
    /// 写入或刷新失败返回底层 I/O 错误；调用方应关闭连接。
    pub async fn write_frame(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.encoder.write_all(bytes).await?;
        self.encoder.flush().await
    }

    /// 原样写入字节但不额外 flush（仅测试/特殊用途；正常帧发送请用 [`ZstdWriter::write_frame`]）。
    pub async fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.encoder.write_all(bytes).await
    }

    /// 刷新 zstd 编码器与底层写入器。
    pub async fn flush(&mut self) -> io::Result<()> {
        self.encoder.flush().await
    }

    /// 结束 zstd 帧并关闭底层写入器（连接关闭时通常直接 drop，无需调用）。
    pub async fn shutdown(&mut self) -> io::Result<()> {
        self.encoder.shutdown().await
    }

    /// 取回底层写入器（可能丢弃编码器内部状态，仅供测试/关闭路径）。
    pub fn into_inner(self) -> W {
        self.encoder.into_inner()
    }
}

/// HPX3 认证后阶段的流式增量 zstd 读取器（包装底层 `AsyncRead`，通常为 TLS 读半部或 duplex）。
pub struct ZstdReader<R> {
    decoder: ZstdDecoder<BufReader<R>>,
}

impl<R: AsyncRead + Unpin> ZstdReader<R> {
    /// 创建增量解码读取器（内部 `BufReader` 仅减少底层 read 次数，不改变流式语义）。
    pub fn new(inner: R) -> Self {
        Self {
            decoder: ZstdDecoder::new(BufReader::new(inner)),
        }
    }

    /// 读取一段已解压的明文字节；`Ok(0)` 表示底层流结束。可能返回任意长度（不保证一帧）。
    pub async fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.decoder.read(buf).await
    }

    /// 读取恰好 `buf.len()` 字节（帧头/小消息读取辅助）；不足则返回 `UnexpectedEof`。
    pub async fn read_exact(&mut self, buf: &mut [u8]) -> io::Result<()> {
        let mut filled = 0;
        while filled < buf.len() {
            let n = self.decoder.read(&mut buf[filled..]).await?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "zstd stream ended before enough bytes were decoded",
                ));
            }
            filled += n;
        }
        Ok(())
    }

    /// 读取恰好 `N` 字节定长数组（小端/大端由调用方解释）。
    pub async fn read_array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut out = [0u8; N];
        self.read_exact(&mut out).await?;
        Ok(out)
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for ZstdReader<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.decoder).poll_read(cx, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::duplex;

    fn pattern(len: usize, seed: u64) -> Vec<u8> {
        let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            out.push((state >> 33) as u8);
        }
        out
    }

    #[tokio::test]
    async fn small_frames_are_readable_immediately_without_eof() {
        let (client_io, server_io) = duplex(256 * 1024);
        let (client_read, client_write) = tokio::io::split(client_io);
        let (server_read, server_write) = tokio::io::split(server_io);
        let mut writer = ZstdWriter::new(client_write, 3);
        let mut reader = ZstdReader::new(server_read);

        // 写第一帧后不关闭写端、不 shutdown；对端必须在限定时间内解出完全相同字节。
        let first = b"frame-one: hello hpx3";
        writer.write_frame(first).await.expect("write frame one");
        let mut buf = vec![0u8; first.len()];
        tokio::time::timeout(Duration::from_secs(2), reader.read_exact(&mut buf))
            .await
            .expect("decoder must produce first frame without EOF")
            .expect("read frame one");
        assert_eq!(buf, first);

        // 第二帧紧随其后，仍无需 EOF。
        let second = pattern(200, 7);
        writer.write_frame(&second).await.expect("write frame two");
        let mut buf2 = vec![0u8; second.len()];
        tokio::time::timeout(Duration::from_secs(2), reader.read_exact(&mut buf2))
            .await
            .expect("decoder must produce second frame without EOF")
            .expect("read frame two");
        assert_eq!(buf2, second);

        // 保持写端存活片刻，确认没有任何依赖 drop 的隐式 flush。
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(writer);
        drop(server_write);
        drop(client_read);
    }

    #[tokio::test]
    async fn many_small_frames_preserve_order_and_boundaries() {
        let (client_io, server_io) = duplex(64 * 1024);
        let (client_read, client_write) = tokio::io::split(client_io);
        let (server_read, _server_write_unused) = tokio::io::split(server_io);
        drop(_server_write_unused);
        let mut writer = ZstdWriter::new(client_write, 1);
        let mut reader = ZstdReader::new(server_read);

        let mut frames = Vec::new();
        for index in 0..100u32 {
            let data = format!(
                "event-{index:03}: {}",
                "x".repeat((index as usize * 7) % 97)
            )
            .into_bytes();
            writer.write_frame(&data).await.expect("write small frame");
            frames.push(data);
        }
        for expected in &frames {
            let mut buf = vec![0u8; expected.len()];
            tokio::time::timeout(Duration::from_secs(5), reader.read_exact(&mut buf))
                .await
                .expect("frame readable in order")
                .expect("read frame");
            assert_eq!(&buf, expected);
        }
        // 写端保持存活：以上全部成功即证明逐帧 flush。
        drop(client_read);
    }

    #[tokio::test]
    async fn large_random_bidirectional_stream_roundtrip() {
        let (a_io, b_io) = duplex(128 * 1024);
        let (a_read, a_write) = tokio::io::split(a_io);
        let (b_read, b_write) = tokio::io::split(b_io);

        let payload_a = std::sync::Arc::new(pattern(2 * 1024 * 1024 + 17, 11));
        let payload_b = std::sync::Arc::new(pattern(1024 * 1024 + 913, 29));

        let writer_a = std::sync::Arc::clone(&payload_a);
        let writer_task = tokio::spawn(async move {
            let mut writer = ZstdWriter::new(a_write, 3);
            let mut offset = 0;
            while offset < writer_a.len() {
                let end = (offset + 65_536).min(writer_a.len());
                writer
                    .write_frame(&writer_a[offset..end])
                    .await
                    .expect("write A chunk");
                offset = end;
            }
            writer.flush().await.expect("final flush");
        });
        let reader_a_data = std::sync::Arc::clone(&payload_a);
        let reader_task = tokio::spawn(async move {
            let mut reader = ZstdReader::new(b_read);
            let mut got = Vec::with_capacity(reader_a_data.len());
            let mut buf = vec![0u8; 8192];
            while got.len() < reader_a_data.len() {
                let n = tokio::time::timeout(Duration::from_secs(10), reader.read(&mut buf))
                    .await
                    .expect("read timeout")
                    .expect("read A");
                assert!(n > 0, "unexpected EOF");
                got.extend_from_slice(&buf[..n]);
            }
            assert_eq!(got, *reader_a_data, "A->B data must match byte-for-byte");
        });

        // 反方向同时进行，证明两个方向互相独立（各一条 zstd 流）；写端与读端必须并发运行，
        // 否则 1 MiB 随机数据超出 duplex 缓冲区时会互相等待而卡住（这正是全双工流的真实语义）。
        let writer_b_data = std::sync::Arc::clone(&payload_b);
        let writer_b_task = tokio::spawn(async move {
            let mut writer_b = ZstdWriter::new(b_write, 3);
            let mut offset = 0;
            while offset < writer_b_data.len() {
                let end = (offset + 65_536).min(writer_b_data.len());
                writer_b
                    .write_frame(&writer_b_data[offset..end])
                    .await
                    .expect("write B chunk");
                offset = end;
            }
            writer_b.flush().await.expect("final flush B");
        });
        let reader_a_data = std::sync::Arc::clone(&payload_b);
        let reader_a_task = tokio::spawn(async move {
            let mut reader_a = ZstdReader::new(a_read);
            let mut got = Vec::with_capacity(reader_a_data.len());
            let mut buf = vec![0u8; 8192];
            while got.len() < reader_a_data.len() {
                let n = tokio::time::timeout(Duration::from_secs(10), reader_a.read(&mut buf))
                    .await
                    .expect("read timeout")
                    .expect("read B");
                assert!(n > 0, "unexpected EOF");
                got.extend_from_slice(&buf[..n]);
            }
            assert_eq!(got, *reader_a_data, "B->A data must match byte-for-byte");
        });

        tokio::try_join!(writer_task, reader_task, writer_b_task, reader_a_task)
            .expect("all zstd tasks succeed");
    }

    #[tokio::test]
    async fn zstd_roundtrip_via_async_read_and_write_traits() {
        let (client_io, server_io) = duplex(32 * 1024);
        let (client_read, client_write) = tokio::io::split(client_io);
        let (server_read, _server_write) = tokio::io::split(server_io);
        let mut writer = ZstdWriter::new(client_write, 9);
        let mut reader = ZstdReader::new(server_read);
        writer.write_frame(b"trait-read").await.expect("write");
        // 通过通用 AsyncReadExt::read_to_end? 不能等 EOF（没有关闭写端）；用 read 直接读。
        let mut buf = [0u8; 10];
        let n = reader.read(&mut buf).await.expect("read");
        assert_eq!(&buf[..n], b"trait-read");
        let _ = tokio::time::timeout(Duration::from_millis(10), reader.read(&mut buf))
            .await
            .is_err();
        drop(client_read);
    }
}
