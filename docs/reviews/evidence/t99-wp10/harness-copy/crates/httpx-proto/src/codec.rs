//! 基础线缆类型读写：大端整数、`bstr`、`str`、头部块 `headers`，以及 [`Reader`] / [`Writer`]。
//!
//! 所有读取都做边界检查：不足返回 [`ProtoError::Truncated`]，不会 panic 或越界切片。
//! 所有长度在分配/复制之前校验：`bstr` 上限 65535、头部块编码总长上限 65535、头名称
//! 1..=256 字节且不含 NUL/CR/LF/冒号、每字段值数量 1..=64、头部值不含 CR/LF/NUL。
//!
//! [`ProtoError`] 同时从本模块 re-export，便于 `use httpx_proto::codec::ProtoError`。

use bytes::{BufMut, Bytes, BytesMut};

pub use crate::error::ProtoError;

/// 头部块中头字段条数上限（protocol.md §3）。
pub const MAX_HEADERS: usize = 512;
/// 单个头名称的字节数上限。
pub const MAX_HEADER_NAME_LEN: usize = 256;
/// 单个头字段的值数量上限（`valueCount` 1..=64）。
pub const MAX_HEADER_VALUES: usize = 64;
/// 单个头值的字节数上限（`bstr` 上限 65535）。
pub const MAX_HEADER_VALUE_LEN: usize = 65_535;
/// 整个 `headers` 块编码总长上限（65535 字节）。
pub const MAX_HEADERS_BLOCK_LEN: usize = 65_535;
/// `bstr` 能表示的最大字节数（`u16::MAX`）。
pub const MAX_BSTR_LEN: usize = 65_535;

/// 一个头字段：原始名称字节 + 1..=64 个值（保持多值顺序，不合并、不规范化）。
///
/// 名称大小写按 HTTP 语义不敏感，但本类型原样保留线上字节。值允许为空字节串，但不得含
/// CR/LF/NUL；名称不得为空或含 NUL/CR/LF/冒号。合法性在编码/解码头部块时校验。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderField {
    /// 原始头名称字节（1..=256 字节，不含 NUL/CR/LF/冒号）。
    pub name: Bytes,
    /// 同一头名称下的值列表（1..=64 个，每个 0..=65535 字节，不含 CR/LF/NUL）。
    pub values: Vec<Bytes>,
}

impl HeaderField {
    /// 以名称与值列表构造头字段（不校验；编码时校验）。
    pub fn new(name: impl Into<Bytes>, values: Vec<Bytes>) -> Self {
        Self {
            name: name.into(),
            values,
        }
    }

    /// 以名称与单个值构造头字段（不校验；编码时校验）。
    pub fn single(name: impl Into<Bytes>, value: impl Into<Bytes>) -> Self {
        Self {
            name: name.into(),
            values: vec![value.into()],
        }
    }
}

/// 校验单个头名称：1..=256 字节，非空，不含 NUL/CR/LF/冒号。
fn validate_header_name(name: &[u8]) -> Result<(), ProtoError> {
    if name.is_empty() {
        return Err(ProtoError::invalid("header name", "must not be empty"));
    }
    if name.len() > MAX_HEADER_NAME_LEN {
        return Err(ProtoError::TooLarge {
            field: "header name",
            length: name.len(),
            max: MAX_HEADER_NAME_LEN,
        });
    }
    if name
        .iter()
        .any(|byte| matches!(*byte, b'\0' | b'\r' | b'\n' | b':'))
    {
        return Err(ProtoError::invalid(
            "header name",
            "must not contain NUL, CR, LF or colon",
        ));
    }
    Ok(())
}

/// 校验单个头值：0..=65535 字节，不含 CR/LF/NUL。
fn validate_header_value(value: &[u8]) -> Result<(), ProtoError> {
    if value.len() > MAX_HEADER_VALUE_LEN {
        return Err(ProtoError::TooLarge {
            field: "header value",
            length: value.len(),
            max: MAX_HEADER_VALUE_LEN,
        });
    }
    if value
        .iter()
        .any(|byte| matches!(*byte, b'\0' | b'\r' | b'\n'))
    {
        return Err(ProtoError::invalid(
            "header value",
            "must not contain CR, LF or NUL",
        ));
    }
    Ok(())
}

/// 校验完整头部块并返回其编码总长（含 `u16 count` 的 2 字节）。
///
/// 供 [`Writer::write_headers`] 与消息编码函数在写入前统一使用，保证“先校验后写”。
pub(crate) fn validate_headers(headers: &[HeaderField]) -> Result<usize, ProtoError> {
    if headers.len() > MAX_HEADERS {
        return Err(ProtoError::TooLarge {
            field: "headers count",
            length: headers.len(),
            max: MAX_HEADERS,
        });
    }
    // u16 count（2 字节）+ 每个字段：bstr name + u16 valueCount + valueCount × bstr value。
    let mut total = 2usize;
    for field in headers {
        validate_header_name(&field.name)?;
        if field.values.is_empty() {
            return Err(ProtoError::invalid(
                "header values",
                "valueCount must be in 1..=64",
            ));
        }
        if field.values.len() > MAX_HEADER_VALUES {
            return Err(ProtoError::TooLarge {
                field: "header valueCount",
                length: field.values.len(),
                max: MAX_HEADER_VALUES,
            });
        }
        total += 2 + field.name.len() + 2;
        if total > MAX_HEADERS_BLOCK_LEN {
            return Err(ProtoError::TooLarge {
                field: "headers block",
                length: total,
                max: MAX_HEADERS_BLOCK_LEN,
            });
        }
        for value in &field.values {
            validate_header_value(value)?;
            total += 2 + value.len();
            if total > MAX_HEADERS_BLOCK_LEN {
                return Err(ProtoError::TooLarge {
                    field: "headers block",
                    length: total,
                    max: MAX_HEADERS_BLOCK_LEN,
                });
            }
        }
    }
    Ok(total)
}

/// 大端读取游标：对 `&[u8]` 做零分配的边界检查读取。
///
/// 每个 `read_*` 方法都带 `context`（字段/结构名），仅用于错误定位；出错时游标不变。
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// 在 `buf` 起始处创建游标。
    pub const fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// 尚未消费的字节数。
    pub const fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// 已消费的字节数。
    pub const fn position(&self) -> usize {
        self.pos
    }

    /// 是否已消费全部字节。
    pub const fn is_empty(&self) -> bool {
        self.pos == self.buf.len()
    }

    /// 读取恰好 `len` 字节并借用返回；不足返回 [`ProtoError::Truncated`]。
    pub fn read_bytes(
        &mut self,
        len: usize,
        context: &'static str,
    ) -> Result<&'a [u8], ProtoError> {
        let remaining = self.remaining();
        if remaining < len {
            return Err(ProtoError::Truncated {
                context,
                needed: len - remaining,
            });
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.buf[start..self.pos])
    }

    /// 读取恰 `N` 字节的定长数组（不足 → [`ProtoError::Truncated`]）。
    pub fn read_array<const N: usize>(
        &mut self,
        context: &'static str,
    ) -> Result<[u8; N], ProtoError> {
        let bytes = self.read_bytes(N, context)?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    /// 读取 1 字节无符号整数。
    pub fn read_u8(&mut self, context: &'static str) -> Result<u8, ProtoError> {
        Ok(self.read_array::<1>(context)?[0])
    }

    /// 读取大端 `u16`。
    pub fn read_u16(&mut self, context: &'static str) -> Result<u16, ProtoError> {
        Ok(u16::from_be_bytes(self.read_array::<2>(context)?))
    }

    /// 读取大端 `u32`。
    pub fn read_u32(&mut self, context: &'static str) -> Result<u32, ProtoError> {
        Ok(u32::from_be_bytes(self.read_array::<4>(context)?))
    }

    /// 读取大端 `u64`。
    pub fn read_u64(&mut self, context: &'static str) -> Result<u64, ProtoError> {
        Ok(u64::from_be_bytes(self.read_array::<8>(context)?))
    }

    /// 读取 `bstr`（`u16 len` + `len` 字节），返回借用的原始字节（不复制、不解释）。
    ///
    /// `len` 由 `u16` 表示，天然不超过 65535；不足返回 [`ProtoError::Truncated`]。
    pub fn read_bstr(&mut self, context: &'static str) -> Result<&'a [u8], ProtoError> {
        let len = usize::from(self.read_u16(context)?);
        self.read_bytes(len, context)
    }

    /// 读取 `str`（UTF-8 语义的 `bstr`），借用返回；非法 UTF-8 返回
    /// [`ProtoError::InvalidUtf8`]（`field = context`）。
    pub fn read_str(&mut self, field: &'static str) -> Result<&'a str, ProtoError> {
        let bytes = self.read_bstr(field)?;
        std::str::from_utf8(bytes).map_err(|_| ProtoError::InvalidUtf8 { field })
    }

    /// 读取 `str` 并复制为拥有所有权的 `String`。
    pub fn read_string(&mut self, field: &'static str) -> Result<String, ProtoError> {
        Ok(self.read_str(field)?.to_owned())
    }

    /// 读取 `headers` 块（protocol.md §3）。
    ///
    /// 顺序：`u16 count`（≤512）→ 逐字段 `bstr name`（1..=256，非空，不含 NUL/CR/LF/冒号）、
    /// `u16 valueCount`（1..=64）→ 逐值 `bstr value`（不含 CR/LF/NUL）。整块编码长度不得超过
    /// 65535 字节；该上限在每一步读取后、复制/分配之前检查。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；非法内容 →
    /// [`ProtoError::InvalidField`]。出错时可能已向返回中的局部 `Vec` 复制过至多 64 KiB 数据，
    /// 但不会按声明长度预分配与 payload 等量的内存。
    pub fn read_headers(&mut self, context: &'static str) -> Result<Vec<HeaderField>, ProtoError> {
        let block_start = self.pos;
        let count = usize::from(self.read_u16(context)?);
        if count > MAX_HEADERS {
            return Err(ProtoError::TooLarge {
                field: "headers count",
                length: count,
                max: MAX_HEADERS,
            });
        }
        let mut headers = Vec::with_capacity(count);
        for _ in 0..count {
            let name = self.read_bstr(context)?;
            self.ensure_headers_block_limit(block_start)?;
            validate_header_name(name)?;
            let value_count = usize::from(self.read_u16(context)?);
            self.ensure_headers_block_limit(block_start)?;
            if value_count == 0 {
                return Err(ProtoError::invalid(
                    "header values",
                    "valueCount must be in 1..=64",
                ));
            }
            if value_count > MAX_HEADER_VALUES {
                return Err(ProtoError::TooLarge {
                    field: "header valueCount",
                    length: value_count,
                    max: MAX_HEADER_VALUES,
                });
            }
            let mut values = Vec::with_capacity(value_count);
            for _ in 0..value_count {
                let value = self.read_bstr(context)?;
                self.ensure_headers_block_limit(block_start)?;
                validate_header_value(value)?;
                values.push(Bytes::copy_from_slice(value));
            }
            headers.push(HeaderField {
                name: Bytes::copy_from_slice(name),
                values,
            });
        }
        Ok(headers)
    }

    /// 校验头部块已消费字节数不超过 65535。
    fn ensure_headers_block_limit(&self, block_start: usize) -> Result<(), ProtoError> {
        let used = self.pos - block_start;
        if used > MAX_HEADERS_BLOCK_LEN {
            return Err(ProtoError::TooLarge {
                field: "headers block",
                length: used,
                max: MAX_HEADERS_BLOCK_LEN,
            });
        }
        Ok(())
    }

    /// 断言已消费全部字节；否则返回 [`ProtoError::TrailingBytes`]（`context` 为结构名）。
    pub fn finish(self, context: &'static str) -> Result<(), ProtoError> {
        let extra = self.remaining();
        if extra != 0 {
            return Err(ProtoError::TrailingBytes { context, extra });
        }
        Ok(())
    }
}

/// 大端写入缓冲：基于 `BytesMut`，写入方法本身不做边界/取值校验，由各消息编码函数在写入前完成。
#[derive(Debug, Default, Clone)]
pub struct Writer {
    buf: BytesMut,
}

impl Writer {
    /// 创建空缓冲。
    pub fn new() -> Self {
        Self {
            buf: BytesMut::new(),
        }
    }

    /// 创建预留 `capacity` 字节的缓冲。
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: BytesMut::with_capacity(capacity),
        }
    }

    /// 当前已写入字节数。
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// 是否尚未写入任何字节。
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// 已写入字节的只读视图。
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    /// 消费缓冲并冻结为引用计数的 [`Bytes`]。
    pub fn into_bytes(self) -> Bytes {
        self.buf.freeze()
    }

    /// 写入 1 字节。
    pub fn write_u8(&mut self, value: u8) {
        self.buf.put_u8(value);
    }

    /// 写入大端 `u16`。
    pub fn write_u16(&mut self, value: u16) {
        self.buf.put_u16(value);
    }

    /// 写入大端 `u32`。
    pub fn write_u32(&mut self, value: u32) {
        self.buf.put_u32(value);
    }

    /// 写入大端 `u64`。
    pub fn write_u64(&mut self, value: u64) {
        self.buf.put_u64(value);
    }

    /// 写入原始字节（不写长度前缀）。
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.put_slice(bytes);
    }

    /// 写入 `bstr`（`u16 len` + 字节）；`bytes.len() > 65535` 返回 [`ProtoError::TooLarge`]
    /// 且不写入任何字节。
    pub fn write_bstr(&mut self, bytes: &[u8]) -> Result<(), ProtoError> {
        let len = u16::try_from(bytes.len()).map_err(|_| ProtoError::TooLarge {
            field: "bstr",
            length: bytes.len(),
            max: MAX_BSTR_LEN,
        })?;
        self.buf.put_u16(len);
        self.buf.put_slice(bytes);
        Ok(())
    }

    /// 写入 `str`（UTF-8 字节的 `bstr`）；超过 65535 字节返回 [`ProtoError::TooLarge`]。
    pub fn write_str(&mut self, value: &str) -> Result<(), ProtoError> {
        self.write_bstr(value.as_bytes())
    }

    /// 编码写入 `headers` 块。
    ///
    /// 先完整校验（条数 ≤512、名称/值数量/值内容、整块编码总长 ≤65535），校验通过后才写入；
    /// 校验失败时缓冲保持不变并返回对应 [`ProtoError`]。
    pub fn write_headers(&mut self, headers: &[HeaderField]) -> Result<(), ProtoError> {
        // 先校验后写：validate_headers 成功即保证下面所有长度都能由 u16 表示。
        let _encoded_len = validate_headers(headers)?;
        self.buf.put_u16(headers.len() as u16);
        for field in headers {
            // 已校验：name 1..=256 字节，因此 u16 转换与写入不会失败。
            let name_len = field.name.len() as u16;
            self.buf.put_u16(name_len);
            self.buf.put_slice(&field.name);
            self.buf.put_u16(field.values.len() as u16);
            for value in &field.values {
                self.buf.put_u16(value.len() as u16);
                self.buf.put_slice(value);
            }
        }
        Ok(())
    }
}
