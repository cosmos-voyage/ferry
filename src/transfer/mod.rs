use std::fmt;
use std::io::{self, Read};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

mod receiver;
mod sender;

pub use sender::DEFAULT_CHUNK_SIZE;

/// 进度回调。可能在多个发送/接收线程中并发调用，实现需要是 `Send + Sync`。
pub type ProgressCallback = Arc<dyn Fn(ProgressEvent) + Send + Sync>;

/// 取消令牌：置为 `true` 后传输会尽快停止。
pub type CancelToken = Arc<AtomicBool>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hashing,
    Connecting,
    Listening,
    Transferring,
    Verifying,
    Finalizing,
}

#[derive(Clone, Debug)]
pub struct ProgressEvent {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
    pub elapsed: Duration,
    pub bound_addr: Option<SocketAddr>,
    pub peer: Option<SocketAddr>,
    pub file_name: Option<String>,
    pub stream_total: Option<u16>,
    pub chunk_size: Option<u32>,
    pub sha256: Option<[u8; 32]>,
}

impl ProgressEvent {
    pub(crate) fn new(phase: Phase, done: u64, total: u64, elapsed: Duration) -> Self {
        Self {
            phase,
            done,
            total,
            elapsed,
            bound_addr: None,
            peer: None,
            file_name: None,
            stream_total: None,
            chunk_size: None,
            sha256: None,
        }
    }
}

#[derive(Debug)]
pub struct SendSummary {
    pub file_name: String,
    pub bytes: u64,
    pub streams: u16,
    pub chunk_size: u32,
    /// 纯传输耗时，不含发送前哈希、连接建立和等待接收端确认。
    pub elapsed: Duration,
    /// 从开始哈希到接收端确认（或确认不可用）的总耗时。
    pub total_elapsed: Duration,
    pub sha256: [u8; 32],
    /// 接收端完成 SHA-256 校验并落盘后通过 ACK 帧确认。
    /// 与 0.1 接收端互通时为 `false`（旧版不发送 ACK）。
    pub receiver_verified: bool,
}

#[derive(Debug)]
pub struct RecvSummary {
    pub file_name: String,
    pub target: PathBuf,
    pub bytes: u64,
    pub streams: u16,
    pub chunk_size: u32,
    /// 纯传输耗时，不含接收后的 SHA-256 校验。
    pub elapsed: Duration,
    /// 从开始监听到完成重命名的总耗时。
    pub total_elapsed: Duration,
    pub sha256: [u8; 32],
    pub verified: bool,
}

/// 发送文件。`progress_cb` 同时用于哈希和传输阶段；`cancel` 置位后尽快停止。
pub fn send_file(
    path: &std::path::Path,
    addr: &str,
    streams: u16,
    progress_cb: ProgressCallback,
    cancel: CancelToken,
) -> Result<SendSummary> {
    sender::run(path, addr, streams, progress_cb, cancel)
}

/// 接收文件到 `out`。`out` 可以是目录（文件名取自 HELLO 元数据），
/// 也可以是不存在的文件路径（CLI `--out` 语义）。
pub fn recv_to(
    out: &std::path::Path,
    listen: &str,
    overwrite: bool,
    progress_cb: ProgressCallback,
    cancel: CancelToken,
) -> Result<RecvSummary> {
    receiver::run(out, listen, overwrite, progress_cb, cancel)
}

/// 与 [`recv_to`] 相同，但第一条连接不设 15 秒握手超时，持续等待发送端直到取消。
/// CLI 保持 `recv_to` 的原有超时行为；GUI 的“开始监听”使用本函数。
pub fn recv_to_wait(
    out: &std::path::Path,
    listen: &str,
    overwrite: bool,
    progress_cb: ProgressCallback,
    cancel: CancelToken,
) -> Result<RecvSummary> {
    receiver::run_wait(out, listen, overwrite, progress_cb, cancel)
}

#[derive(Debug)]
pub struct TransferCancelled;

impl fmt::Display for TransferCancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("传输已取消")
    }
}

impl std::error::Error for TransferCancelled {}

#[derive(Debug)]
pub struct TargetExists(pub PathBuf);

impl fmt::Display for TargetExists {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "目标文件已存在：{}（使用 --force 覆盖）",
            self.0.display()
        )
    }
}

impl std::error::Error for TargetExists {}

#[derive(Debug)]
pub struct PartExists(pub PathBuf);

impl fmt::Display for PartExists {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "临时文件已存在：{}（使用 --force 覆盖）",
            self.0.display()
        )
    }
}

impl std::error::Error for PartExists {}

#[derive(Debug)]
pub struct ShaMismatch {
    pub expected: [u8; 32],
    pub actual: [u8; 32],
    pub part: PathBuf,
}

impl fmt::Display for ShaMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SHA-256 校验失败：期望 {}，实际 {}；已保留 {}",
            crate::stats::hex32(&self.expected),
            crate::stats::hex32(&self.actual),
            self.part.display()
        )
    }
}

impl std::error::Error for ShaMismatch {}

pub fn is_cancelled(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.downcast_ref::<TransferCancelled>().is_some())
}

pub(crate) fn cancelled() -> anyhow::Error {
    TransferCancelled.into()
}

/// 带取消与空闲超时的精确读取。socket 需设置较短的 `read_timeout`，
/// 这样取消和超时都能在不关闭连接的情况下被观察到。
pub(crate) fn read_exact_cancellable(
    stream: &mut TcpStream,
    buf: &mut [u8],
    cancel: &AtomicBool,
    abort: &AtomicBool,
    idle_timeout: Duration,
    abort_message: &str,
) -> Result<()> {
    let mut filled = 0;
    let mut last_progress = Instant::now();
    while filled < buf.len() {
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        if abort.load(Ordering::SeqCst) {
            bail!("{abort_message}");
        }
        match stream.read(&mut buf[filled..]) {
            Ok(0) if filled == 0 => bail!("连接被对端关闭"),
            Ok(0) => bail!("连接在数据中途关闭"),
            Ok(n) => {
                filled += n;
                last_progress = Instant::now();
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if last_progress.elapsed() > idle_timeout {
                    bail!("读取超时（{idle_timeout:?} 无数据）");
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err).context("读取 socket 失败"),
        }
    }
    Ok(())
}
