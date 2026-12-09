use std::io::{self, Write};
use std::path::Path;

use anyhow::{ensure, Context, Result};

pub const MAGIC: [u8; 4] = *b"FRRY";
pub const VERSION: u16 = 1;
pub const HEADER_LEN: usize = 12;
pub const MAX_NAME_LEN: usize = 4096;
pub const MAX_STREAMS: u16 = 32;
pub const MAX_CHUNK_SIZE: u32 = 64 * 1024 * 1024;
pub const HELLO_FIXED_LEN: usize = 50;
pub const CHUNK_PREFIX_LEN: usize = HEADER_LEN + 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MsgType {
    Hello = 1,
    Chunk = 2,
    Done = 3,
    /// 0.2 起接收端在 SHA-256 校验并落盘后发送的可选确认帧。
    /// 旧版接收端不会发送，旧版发送端也不会读取，因此保持协议版本不变。
    Ack = 4,
}

impl MsgType {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Hello),
            2 => Some(Self::Chunk),
            3 => Some(Self::Done),
            4 => Some(Self::Ack),
            _ => None,
        }
    }

    fn max_payload_len(self) -> u32 {
        match self {
            Self::Hello => (HELLO_FIXED_LEN + MAX_NAME_LEN) as u32,
            Self::Chunk => 8 + MAX_CHUNK_SIZE,
            Self::Done | Self::Ack => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub msg_type: MsgType,
    pub payload_len: u32,
}

impl FrameHeader {
    pub fn new(msg_type: MsgType, payload_len: u32) -> Result<Self> {
        ensure!(
            payload_len <= msg_type.max_payload_len(),
            "{msg_type:?} 帧负载过大：{payload_len} 字节"
        );
        Ok(Self {
            msg_type,
            payload_len,
        })
    }

    pub fn to_bytes(self) -> [u8; HEADER_LEN] {
        let mut buf = [0u8; HEADER_LEN];
        buf[0..4].copy_from_slice(&MAGIC);
        buf[4..6].copy_from_slice(&VERSION.to_be_bytes());
        buf[6] = self.msg_type as u8;
        buf[7] = 0;
        buf[8..12].copy_from_slice(&self.payload_len.to_be_bytes());
        buf
    }

    pub fn write_to<W: Write>(self, writer: &mut W) -> io::Result<()> {
        writer.write_all(&self.to_bytes())
    }

    #[cfg(test)]
    pub fn read_from<R: std::io::Read>(reader: &mut R) -> Result<Self> {
        let mut buf = [0u8; HEADER_LEN];
        reader.read_exact(&mut buf).context("读取帧头失败")?;
        Self::decode(&buf)
    }

    pub fn decode(buf: &[u8]) -> Result<Self> {
        ensure!(buf.len() >= HEADER_LEN, "帧头长度不足");
        ensure!(buf[0..4] == MAGIC, "magic 不匹配，不是 ferry 协议");
        let version = u16::from_be_bytes([buf[4], buf[5]]);
        ensure!(
            version == VERSION,
            "协议版本不支持：收到 {version}，期望 {VERSION}"
        );
        let msg_type =
            MsgType::from_u8(buf[6]).with_context(|| format!("未知帧类型：{}", buf[6]))?;
        let payload_len = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
        Self::new(msg_type, payload_len)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub file_name: String,
    pub file_size: u64,
    pub sha256: [u8; 32],
    pub stream_total: u16,
    pub stream_index: u16,
    pub chunk_size: u32,
}

impl Hello {
    pub fn payload_len(&self) -> u32 {
        (HELLO_FIXED_LEN + self.file_name.len()) as u32
    }

    pub fn validate(&self) -> Result<()> {
        validate_file_name(&self.file_name)?;
        ensure!(
            (1..=MAX_STREAMS).contains(&self.stream_total),
            "stream 总数超出范围：{}",
            self.stream_total
        );
        ensure!(
            self.stream_index < self.stream_total,
            "stream_index {} 超出总数 {}",
            self.stream_index,
            self.stream_total
        );
        ensure!(
            self.chunk_size > 0 && self.chunk_size <= MAX_CHUNK_SIZE,
            "chunk_size 超出范围：{}",
            self.chunk_size
        );
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let name = self.file_name.as_bytes();
        let mut buf = Vec::with_capacity(HELLO_FIXED_LEN + name.len());
        buf.extend_from_slice(&(name.len() as u16).to_be_bytes());
        buf.extend_from_slice(&self.file_size.to_be_bytes());
        buf.extend_from_slice(&self.sha256);
        buf.extend_from_slice(&self.stream_total.to_be_bytes());
        buf.extend_from_slice(&self.stream_index.to_be_bytes());
        buf.extend_from_slice(&self.chunk_size.to_be_bytes());
        buf.extend_from_slice(name);
        Ok(buf)
    }

    pub fn decode(buf: &[u8]) -> Result<Self> {
        ensure!(buf.len() >= HELLO_FIXED_LEN, "HELLO 负载过短");
        let name_len = u16::from_be_bytes([buf[0], buf[1]]) as usize;
        ensure!(name_len > 0, "HELLO 文件名长度为零");
        ensure!(name_len <= MAX_NAME_LEN, "HELLO 文件名过长");
        ensure!(
            buf.len() == HELLO_FIXED_LEN + name_len,
            "HELLO 负载长度不匹配：声明 {name_len} 字节文件名，实际负载 {} 字节",
            buf.len()
        );
        let file_size = u64::from_be_bytes(buf[2..10].try_into().expect("长度已检查"));
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&buf[10..42]);
        let stream_total = u16::from_be_bytes([buf[42], buf[43]]);
        let stream_index = u16::from_be_bytes([buf[44], buf[45]]);
        let chunk_size = u32::from_be_bytes([buf[46], buf[47], buf[48], buf[49]]);
        let file_name = std::str::from_utf8(&buf[HELLO_FIXED_LEN..])
            .context("文件名不是合法 UTF-8")?
            .to_string();
        let hello = Self {
            file_name,
            file_size,
            sha256,
            stream_total,
            stream_index,
            chunk_size,
        };
        hello.validate()?;
        Ok(hello)
    }

    pub fn matches_metadata(&self, other: &Self) -> bool {
        self.file_name == other.file_name
            && self.file_size == other.file_size
            && self.sha256 == other.sha256
            && self.stream_total == other.stream_total
            && self.chunk_size == other.chunk_size
    }
}

pub fn validate_file_name(name: &str) -> Result<()> {
    ensure!(!name.is_empty(), "文件名为空");
    ensure!(
        name.len() <= MAX_NAME_LEN,
        "文件名过长（{} 字节，上限 {MAX_NAME_LEN}）",
        name.len()
    );
    ensure!(!name.contains('\0'), "文件名包含 NUL 字节");
    ensure!(
        !name.contains('/') && !name.contains('\\'),
        "文件名不能包含路径分隔符：{name:?}"
    );
    ensure!(name != "." && name != "..", "非法文件名：{name:?}");
    ensure!(
        Path::new(name)
            .file_name()
            .is_some_and(|part| part == std::ffi::OsStr::new(name)),
        "文件名必须是纯 basename：{name:?}"
    );
    Ok(())
}

pub fn encode_chunk_prefix(offset: u64, data_len: u64) -> Result<[u8; CHUNK_PREFIX_LEN]> {
    let data_len = u32::try_from(data_len).context("chunk 数据长度超出 u32")?;
    let payload_len = data_len.checked_add(8).context("chunk 负载长度溢出")?;
    let header = FrameHeader::new(MsgType::Chunk, payload_len)?;
    let mut buf = [0u8; CHUNK_PREFIX_LEN];
    buf[..HEADER_LEN].copy_from_slice(&header.to_bytes());
    buf[HEADER_LEN..].copy_from_slice(&offset.to_be_bytes());
    Ok(buf)
}

pub fn decode_chunk_offset(payload: &[u8]) -> Result<u64> {
    ensure!(payload.len() >= 8, "CHUNK 负载过短");
    Ok(u64::from_be_bytes(
        payload[..8].try_into().expect("长度已检查"),
    ))
}

pub fn write_done<W: Write>(writer: &mut W) -> io::Result<()> {
    FrameHeader::new(MsgType::Done, 0)
        .expect("DONE 帧头固定合法")
        .write_to(writer)
}

pub fn write_ack<W: Write>(writer: &mut W) -> io::Result<()> {
    FrameHeader::new(MsgType::Ack, 0)
        .expect("ACK 帧头固定合法")
        .write_to(writer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample_hello() -> Hello {
        Hello {
            file_name: "视频 素材.bin".to_string(),
            file_size: 1_234_567_890,
            sha256: [7u8; 32],
            stream_total: 8,
            stream_index: 3,
            chunk_size: 4 * 1024 * 1024,
        }
    }

    #[test]
    fn frame_header_roundtrip() {
        for msg_type in [MsgType::Hello, MsgType::Chunk, MsgType::Done, MsgType::Ack] {
            let header = FrameHeader::new(msg_type, 0).unwrap();
            let bytes = header.to_bytes();
            let decoded = FrameHeader::decode(&bytes).unwrap();
            assert_eq!(header, decoded);
        }
    }

    #[test]
    fn rejects_bad_magic_and_version() {
        let mut bytes = FrameHeader::new(MsgType::Done, 0).unwrap().to_bytes();
        bytes[0] = b'X';
        assert!(FrameHeader::decode(&bytes).is_err());

        let mut bytes = FrameHeader::new(MsgType::Done, 0).unwrap().to_bytes();
        bytes[5] = 9;
        let err = FrameHeader::decode(&bytes).unwrap_err().to_string();
        assert!(err.contains("版本"), "{err}");
    }

    #[test]
    fn rejects_unknown_type_and_oversized_payload() {
        let mut bytes = FrameHeader::new(MsgType::Done, 0).unwrap().to_bytes();
        bytes[6] = 42;
        assert!(FrameHeader::decode(&bytes).is_err());

        let mut bytes = FrameHeader::new(MsgType::Done, 0).unwrap().to_bytes();
        bytes[8..12].copy_from_slice(&1_000u32.to_be_bytes());
        assert!(FrameHeader::decode(&bytes).is_err());

        assert!(FrameHeader::new(MsgType::Done, 1).is_err());
        assert!(FrameHeader::new(MsgType::Chunk, 8 + MAX_CHUNK_SIZE + 1).is_err());
    }

    #[test]
    fn frame_header_read_from_truncated() {
        let bytes = FrameHeader::new(MsgType::Done, 0).unwrap().to_bytes();
        let mut cursor = Cursor::new(&bytes[..HEADER_LEN - 1]);
        assert!(FrameHeader::read_from(&mut cursor).is_err());
    }

    #[test]
    fn hello_roundtrip_with_unicode_name() {
        let hello = sample_hello();
        let payload = hello.encode().unwrap();
        assert_eq!(payload.len(), hello.payload_len() as usize);
        let decoded = Hello::decode(&payload).unwrap();
        assert_eq!(hello, decoded);
        assert_eq!(decoded.file_name, "视频 素材.bin");
    }

    #[test]
    fn hello_rejects_truncated_or_trailing_bytes() {
        let payload = sample_hello().encode().unwrap();
        assert!(Hello::decode(&payload[..payload.len() - 1]).is_err());
        let mut longer = payload.clone();
        longer.push(0);
        assert!(Hello::decode(&longer).is_err());
        assert!(Hello::decode(&[]).is_err());
    }

    #[test]
    fn hello_rejects_unsafe_names() {
        for name in ["", ".", "..", "../evil", "a/b", "a\\b", "x\0y"] {
            let mut hello = sample_hello();
            hello.file_name = name.to_string();
            assert!(hello.validate().is_err(), "应拒绝文件名 {name:?}");
        }
        validate_file_name("正常-文件_01.tar.gz").unwrap();
        validate_file_name(&"长".repeat(MAX_NAME_LEN / 3)).unwrap();
    }

    #[test]
    fn hello_rejects_bad_stream_and_chunk_values() {
        let mut hello = sample_hello();
        hello.stream_total = 0;
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.stream_total = MAX_STREAMS + 1;
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.stream_index = hello.stream_total;
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.stream_index = 0;
        hello.chunk_size = 0;
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.chunk_size = MAX_CHUNK_SIZE + 1;
        assert!(hello.validate().is_err());
    }

    #[test]
    fn hello_metadata_match_ignores_stream_index() {
        let a = sample_hello();
        let mut b = a.clone();
        b.stream_index = 7;
        assert!(a.matches_metadata(&b));

        let mut c = a.clone();
        c.chunk_size *= 2;
        assert!(!a.matches_metadata(&c));
    }

    #[test]
    fn chunk_prefix_encodes_header_and_offset() {
        let offset = 12_345_678_901u64;
        let prefix = encode_chunk_prefix(offset, 4096).unwrap();
        let header = FrameHeader::decode(&prefix[..HEADER_LEN]).unwrap();
        assert_eq!(header.msg_type, MsgType::Chunk);
        assert_eq!(header.payload_len, 4096 + 8);
        assert_eq!(decode_chunk_offset(&prefix[HEADER_LEN..]).unwrap(), offset);
        assert!(decode_chunk_offset(&prefix[HEADER_LEN..HEADER_LEN + 4]).is_err());
    }

    #[test]
    fn done_frame_has_empty_payload() {
        let mut buf = Vec::new();
        write_done(&mut buf).unwrap();
        let header = FrameHeader::decode(&buf).unwrap();
        assert_eq!(header.msg_type, MsgType::Done);
        assert_eq!(header.payload_len, 0);
    }

    #[test]
    fn ack_frame_has_empty_payload() {
        let mut buf = Vec::new();
        write_ack(&mut buf).unwrap();
        let header = FrameHeader::decode(&buf).unwrap();
        assert_eq!(header.msg_type, MsgType::Ack);
        assert_eq!(header.payload_len, 0);
        assert!(FrameHeader::new(MsgType::Ack, 1).is_err());
    }
}
