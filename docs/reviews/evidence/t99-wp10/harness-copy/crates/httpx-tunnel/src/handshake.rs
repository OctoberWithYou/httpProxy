//! 预认证明文帧的精确异步读写（服务端与客户端握手共用）。
//!
//! 预认证阶段帧不压缩、直接写在 TLS 流上。为避免 TLS/异步读取的预取越过 `SERVER_AUTH_OK`
//! 边界吞掉随后 zstd 流的字节，这里只按“10 字节帧头 + 精确 payload 长度”读取，绝不预读。

use std::io;

use bytes::Bytes;
use httpx_proto::{Frame, FrameCodec, FrameHeader, HEADER_LEN};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// 预认证明文帧读取错误：底层 I/O 与协议违规分开，便于服务端决定是否尽力发送 `SERVER_REJECT`。
#[derive(Debug)]
pub(crate) enum PlainReadError {
    /// 读取帧头/payload 时 I/O 失败或提前 EOF。
    Io(io::Error),
    /// 帧头/长度/类型不符合预认证规则。
    Protocol(httpx_proto::ProtoError),
}

/// 精确读取一个预认证明文帧。
///
/// 先 `read_exact` 10 字节头，经 [`FrameHeader::decode`] 按 `codec.limits()` 校验（类型/阶段/
/// flags/streamId/length 上限）后再按已校验长度读取 payload；超限/非法帧不会分配与声明长度
/// 成比例的内存，也不会开始读取 payload。
pub(crate) async fn read_plain_frame<S: AsyncRead + Unpin>(
    stream: &mut S,
    codec: &FrameCodec,
) -> Result<Frame, PlainReadError> {
    let mut header_bytes = [0u8; HEADER_LEN];
    stream
        .read_exact(&mut header_bytes)
        .await
        .map_err(PlainReadError::Io)?;
    let header =
        FrameHeader::decode(&header_bytes, codec.limits()).map_err(PlainReadError::Protocol)?;
    let length = header.length as usize;
    let mut payload = vec![0u8; length];
    if length > 0 {
        stream
            .read_exact(&mut payload)
            .await
            .map_err(PlainReadError::Io)?;
    }
    Ok(Frame {
        typ: header.typ,
        flags: header.flags,
        stream_id: header.stream_id,
        payload: Bytes::from(payload),
    })
}

/// 编码并写出一个预认证明文帧，随后 flush 底层 TLS 流。
pub(crate) async fn write_plain_frame<S: AsyncWrite + Unpin>(
    stream: &mut S,
    codec: &FrameCodec,
    frame: &Frame,
) -> Result<(), PlainWriteError> {
    let bytes = codec
        .encode_frame(frame)
        .map_err(PlainWriteError::Protocol)?;
    stream
        .write_all(&bytes)
        .await
        .map_err(PlainWriteError::Io)?;
    stream.flush().await.map_err(PlainWriteError::Io)
}

/// 预认证明文帧写出错误。
#[derive(Debug)]
pub(crate) enum PlainWriteError {
    /// 编码校验失败（本地构造的握手消息不应发生）。
    Protocol(httpx_proto::ProtoError),
    /// 底层写/flush 失败。
    Io(io::Error),
}
