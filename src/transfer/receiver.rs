use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use socket2::SockRef;

use super::{
    cancelled, read_exact_cancellable, CancelToken, PartExists, Phase, ProgressCallback,
    ProgressEvent, RecvSummary, ShaMismatch, TargetExists,
};
use crate::checksum;
use crate::protocol::{self, Hello, MsgType};
use crate::zerocopy;

const SOCKET_BUFFER_SIZE: usize = 4 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(120);
const READ_POLL_TIMEOUT: Duration = Duration::from_millis(500);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_CHUNK_COUNT: u64 = 64 * 1024 * 1024;
const PROGRESS_STEP: u64 = 4 * 1024 * 1024;

struct RecvCtx {
    file: Arc<File>,
    received: AtomicU64,
    claimed: Vec<AtomicBool>,
    abort: AtomicBool,
    cancel: CancelToken,
    progress: ProgressCallback,
    transfer_started: Instant,
    sockets: Mutex<Vec<TcpStream>>,
    first_error: Mutex<Option<anyhow::Error>>,
}

impl RecvCtx {
    fn record_error(&self, err: anyhow::Error) {
        if let Ok(mut slot) = self.first_error.lock() {
            if slot.is_none() {
                *slot = Some(err);
            }
        }
    }

    fn shutdown_sockets(&self) {
        if let Ok(sockets) = self.sockets.lock() {
            for socket in sockets.iter() {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    }
}

pub(crate) fn run(
    out: &Path,
    listen: &str,
    overwrite: bool,
    progress: ProgressCallback,
    cancel: CancelToken,
) -> Result<RecvSummary> {
    run_with_wait(out, listen, overwrite, progress, cancel, false)
}

/// 与 [`run`] 相同，但第一条连接不设握手超时：持续监听直到发送端连接或取消。
pub(crate) fn run_wait(
    out: &Path,
    listen: &str,
    overwrite: bool,
    progress: ProgressCallback,
    cancel: CancelToken,
) -> Result<RecvSummary> {
    run_with_wait(out, listen, overwrite, progress, cancel, true)
}

fn run_with_wait(
    out: &Path,
    listen: &str,
    overwrite: bool,
    progress: ProgressCallback,
    cancel: CancelToken,
    wait_for_first: bool,
) -> Result<RecvSummary> {
    let overall_started = Instant::now();
    let listener = TcpListener::bind(listen).with_context(|| format!("无法监听 {listen}"))?;
    listener
        .set_nonblocking(true)
        .context("设置监听 socket 非阻塞失败")?;
    let local = listener.local_addr().context("获取监听地址失败")?;
    {
        let mut event = ProgressEvent::new(Phase::Listening, 0, 0, Duration::ZERO);
        event.bound_addr = Some(local);
        progress(event);
    }

    let (first_stream, first_hello) = accept_hello(&listener, &cancel, wait_for_first)?;
    let stream_total = first_hello.stream_total;
    let mut seen = HashSet::new();
    seen.insert(first_hello.stream_index);
    let mut connections = vec![(first_stream, first_hello.clone())];

    for _ in 1..stream_total {
        let (stream, hello) = accept_hello(&listener, &cancel, false)?;
        ensure!(
            hello.matches_metadata(&first_hello),
            "流 #{} 的 HELLO 元数据与首条连接不一致",
            hello.stream_index
        );
        ensure!(
            seen.insert(hello.stream_index),
            "重复的 stream_index：{}",
            hello.stream_index
        );
        connections.push((stream, hello));
    }
    ensure!(
        seen.len() == stream_total as usize,
        "连接数量不足：期望 {stream_total}，收到 {}",
        seen.len()
    );

    let target = resolve_target(out, &first_hello.file_name)?;
    if target.exists() {
        ensure!(
            !target.is_dir(),
            "目标路径是目录，无法作为文件写入：{}",
            target.display()
        );
        if !overwrite {
            return Err(TargetExists(target).into());
        }
    }
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("无法创建目录：{}", parent.display()))?;
        }
    }
    let chunk_size = first_hello.chunk_size as u64;
    let chunk_count = first_hello.file_size.div_ceil(chunk_size);
    ensure!(
        chunk_count <= MAX_CHUNK_COUNT,
        "chunk 数量过大（{chunk_count}），拒绝接收"
    );
    let chunk_count = chunk_count as usize;

    let part = part_path(&target);
    if part.exists() && !overwrite {
        return Err(PartExists(part).into());
    }
    let part_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&part)
        .with_context(|| format!("无法创建临时文件：{}", part.display()))?;
    part_file
        .set_len(first_hello.file_size)
        .with_context(|| format!("预分配文件失败：{}", part.display()))?;

    let ack_stream = connections
        .iter()
        .find(|(_, hello)| hello.stream_index == 0)
        .and_then(|(stream, _)| {
            let clone = stream.try_clone().ok()?;
            clone.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
            Some(clone)
        });
    let shutdown_sockets = connections
        .iter()
        .filter_map(|(stream, _)| stream.try_clone().ok())
        .collect();

    let transfer_started = Instant::now();
    let verify_cancel = Arc::clone(&cancel);
    let ctx = Arc::new(RecvCtx {
        file: Arc::new(part_file),
        received: AtomicU64::new(0),
        claimed: (0..chunk_count).map(|_| AtomicBool::new(false)).collect(),
        abort: AtomicBool::new(false),
        cancel,
        progress: Arc::clone(&progress),
        transfer_started,
        sockets: Mutex::new(shutdown_sockets),
        first_error: Mutex::new(None),
    });

    {
        let mut event = ProgressEvent::new(
            Phase::Transferring,
            0,
            first_hello.file_size,
            Duration::ZERO,
        );
        event.file_name = Some(first_hello.file_name.clone());
        event.stream_total = Some(stream_total);
        event.chunk_size = Some(first_hello.chunk_size);
        event.sha256 = Some(first_hello.sha256);
        progress(event);
    }

    let mut handles = Vec::with_capacity(connections.len());
    for (stream, hello) in connections {
        let ctx = Arc::clone(&ctx);
        handles.push(thread::spawn(move || recv_worker(stream, &hello, &ctx)));
    }

    while !handles.iter().all(|handle| handle.is_finished()) {
        if ctx.cancel.load(Ordering::SeqCst) {
            ctx.abort.store(true, Ordering::SeqCst);
            ctx.shutdown_sockets();
        }
        thread::sleep(Duration::from_millis(20));
    }

    for handle in handles {
        if handle.join().is_err() {
            ctx.abort.store(true, Ordering::SeqCst);
            ctx.record_error(anyhow::anyhow!("接收线程 panic"));
        }
    }
    let transfer_elapsed = transfer_started.elapsed();
    let first_error = ctx.first_error.lock().ok().and_then(|mut slot| slot.take());

    if ctx.cancel.load(Ordering::SeqCst) {
        return Err(cancelled());
    }
    if let Some(err) = first_error {
        return Err(err).with_context(|| format!("接收失败，未完成数据保留在 {}", part.display()));
    }

    let received = ctx.received.load(Ordering::Relaxed);
    ensure!(
        received == first_hello.file_size,
        "接收字节数不匹配：收到 {received}，期望 {}；未完成数据保留在 {}",
        first_hello.file_size,
        part.display()
    );
    ensure!(
        ctx.claimed.iter().all(|flag| flag.load(Ordering::Relaxed)),
        "存在未接收的 chunk；未完成数据保留在 {}",
        part.display()
    );
    drop(ctx);

    {
        let mut event =
            ProgressEvent::new(Phase::Verifying, 0, first_hello.file_size, Duration::ZERO);
        event.file_name = Some(first_hello.file_name.clone());
        event.stream_total = Some(stream_total);
        event.chunk_size = Some(first_hello.chunk_size);
        event.sha256 = Some(first_hello.sha256);
        progress(event);
    }
    let verify_started = Instant::now();
    let mut last_verify_report = 0u64;
    let actual = checksum::sha256_file_with_progress(&part, &verify_cancel, |done| {
        if done == first_hello.file_size || done - last_verify_report >= PROGRESS_STEP {
            last_verify_report = done;
            let mut event = ProgressEvent::new(
                Phase::Verifying,
                done,
                first_hello.file_size,
                verify_started.elapsed(),
            );
            event.file_name = Some(first_hello.file_name.clone());
            event.stream_total = Some(stream_total);
            event.chunk_size = Some(first_hello.chunk_size);
            event.sha256 = Some(first_hello.sha256);
            progress(event);
        }
    })
    .with_context(|| format!("校验临时文件失败：{}", part.display()))?;
    {
        let mut event = ProgressEvent::new(
            Phase::Verifying,
            first_hello.file_size,
            first_hello.file_size,
            verify_started.elapsed(),
        );
        event.file_name = Some(first_hello.file_name.clone());
        event.stream_total = Some(stream_total);
        event.chunk_size = Some(first_hello.chunk_size);
        event.sha256 = Some(first_hello.sha256);
        progress(event);
    }

    if actual != first_hello.sha256 {
        return Err(ShaMismatch {
            expected: first_hello.sha256,
            actual,
            part,
        }
        .into());
    }

    {
        let mut event = ProgressEvent::new(
            Phase::Finalizing,
            first_hello.file_size,
            first_hello.file_size,
            transfer_elapsed,
        );
        event.file_name = Some(first_hello.file_name.clone());
        event.stream_total = Some(stream_total);
        event.chunk_size = Some(first_hello.chunk_size);
        event.sha256 = Some(first_hello.sha256);
        progress(event);
    }

    replace_file(&part, &target, overwrite)?;

    if let Some(mut ack) = ack_stream {
        let _ = protocol::write_ack(&mut ack).and_then(|_| ack.flush());
    }

    Ok(RecvSummary {
        file_name: first_hello.file_name,
        target,
        bytes: first_hello.file_size,
        streams: stream_total,
        chunk_size: first_hello.chunk_size,
        elapsed: transfer_elapsed,
        total_elapsed: overall_started.elapsed(),
        sha256: actual,
        verified: true,
    })
}

fn accept_hello(
    listener: &TcpListener,
    cancel: &AtomicBool,
    wait_for_first: bool,
) -> Result<(TcpStream, Hello)> {
    let (mut stream, peer) = accept_with_timeout(listener, cancel, wait_for_first)?;
    stream
        .set_nonblocking(false)
        .context("设置连接为阻塞模式失败")?;
    stream.set_nodelay(true).context("设置 TCP_NODELAY 失败")?;
    stream
        .set_read_timeout(Some(READ_POLL_TIMEOUT))
        .context("设置读取超时失败")?;
    let sock = SockRef::from(&stream);
    let _ = sock.set_recv_buffer_size(SOCKET_BUFFER_SIZE);

    let mut header_buf = [0u8; protocol::HEADER_LEN];
    let abort = AtomicBool::new(false);
    read_exact_cancellable(
        &mut stream,
        &mut header_buf,
        cancel,
        &abort,
        IO_TIMEOUT,
        "读取 HELLO 期间中止",
    )
    .with_context(|| format!("从 {peer} 读取 HELLO 帧头失败"))?;
    let header = protocol::FrameHeader::decode(&header_buf)?;
    ensure!(
        header.msg_type == MsgType::Hello,
        "连接 {peer} 的首帧不是 HELLO"
    );
    let mut payload = vec![0u8; header.payload_len as usize];
    read_exact_cancellable(
        &mut stream,
        &mut payload,
        cancel,
        &abort,
        IO_TIMEOUT,
        "读取 HELLO 期间中止",
    )
    .with_context(|| format!("从 {peer} 读取 HELLO 负载失败"))?;
    let hello =
        Hello::decode(&payload).with_context(|| format!("解析来自 {peer} 的 HELLO 失败"))?;
    Ok((stream, hello))
}

fn accept_with_timeout(
    listener: &TcpListener,
    cancel: &AtomicBool,
    wait_for_first: bool,
) -> Result<(TcpStream, SocketAddr)> {
    let deadline = (!wait_for_first).then(|| Instant::now() + HANDSHAKE_TIMEOUT);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        match listener.accept() {
            Ok((stream, peer)) => return Ok((stream, peer)),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    bail!("等待连接超时（{HANDSHAKE_TIMEOUT:?}）");
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => return Err(err).context("accept 连接失败"),
        }
    }
}

fn recv_worker(mut stream: TcpStream, hello: &Hello, ctx: &RecvCtx) {
    if let Err(err) = recv_worker_inner(&mut stream, hello, ctx) {
        ctx.record_error(err);
        ctx.abort.store(true, Ordering::SeqCst);
        ctx.shutdown_sockets();
    }
}

fn recv_worker_inner(stream: &mut TcpStream, hello: &Hello, ctx: &RecvCtx) -> Result<()> {
    let stream_index = hello.stream_index;
    let chunk_size = hello.chunk_size as u64;
    let file_size = hello.file_size;
    let mut buf = Vec::new();
    let abort_message = format!("流 #{stream_index} 因其他流出错而中止");

    loop {
        if ctx.cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        if ctx.abort.load(Ordering::Relaxed) {
            bail!("{abort_message}");
        }
        let mut header_buf = [0u8; protocol::HEADER_LEN];
        read_exact_cancellable(
            stream,
            &mut header_buf,
            &ctx.cancel,
            &ctx.abort,
            IO_TIMEOUT,
            &abort_message,
        )
        .with_context(|| format!("流 #{stream_index} 读取帧头失败"))?;
        let header = protocol::FrameHeader::decode(&header_buf)?;
        match header.msg_type {
            MsgType::Hello => bail!("流 #{stream_index} 收到重复的 HELLO"),
            MsgType::Ack => bail!("流 #{stream_index} 收到非预期的 ACK"),
            MsgType::Done => {
                ensure!(
                    header.payload_len == 0,
                    "流 #{stream_index} 的 DONE 帧带有负载"
                );
                return Ok(());
            }
            MsgType::Chunk => {
                ensure!(
                    header.payload_len >= 8 && header.payload_len as u64 <= chunk_size + 8,
                    "流 #{stream_index} 的 CHUNK 长度非法：{}",
                    header.payload_len
                );
                let payload_len = header.payload_len as usize;
                if buf.len() < payload_len {
                    buf.resize(payload_len, 0);
                }
                read_exact_cancellable(
                    stream,
                    &mut buf[..payload_len],
                    &ctx.cancel,
                    &ctx.abort,
                    IO_TIMEOUT,
                    &abort_message,
                )
                .with_context(|| format!("流 #{stream_index} 读取 CHUNK 负载失败"))?;

                let offset = protocol::decode_chunk_offset(&buf[..8])?;
                ensure!(
                    offset < file_size,
                    "流 #{stream_index} 的 chunk offset 越界：{offset} >= {file_size}"
                );
                ensure!(
                    offset % chunk_size == 0,
                    "流 #{stream_index} 的 chunk offset 未对齐：{offset}"
                );
                let expected_len = chunk_size.min(file_size - offset);
                ensure!(
                    (payload_len - 8) as u64 == expected_len,
                    "流 #{stream_index} 的 chunk 长度错误：offset={offset}，收到 {}，期望 {expected_len}",
                    payload_len - 8
                );
                let chunk_index = (offset / chunk_size) as usize;
                ensure!(
                    chunk_index < ctx.claimed.len(),
                    "流 #{stream_index} 的 chunk 索引越界：{chunk_index}"
                );
                ensure!(
                    !ctx.claimed[chunk_index].swap(true, Ordering::SeqCst),
                    "重复的 chunk：offset={offset}"
                );

                zerocopy::write_all_at(&ctx.file, &buf[8..payload_len], offset)
                    .with_context(|| format!("写入 chunk 失败：offset={offset}"))?;
                let done = ctx.received.fetch_add(expected_len, Ordering::Relaxed) + expected_len;
                let mut event = ProgressEvent::new(
                    Phase::Transferring,
                    done,
                    file_size,
                    ctx.transfer_started.elapsed(),
                );
                event.stream_total = Some(hello.stream_total);
                (ctx.progress)(event);
            }
        }
    }
}

fn resolve_target(out: &Path, name: &str) -> Result<PathBuf> {
    let raw = out.to_string_lossy();
    let target = if out == Path::new(".") {
        PathBuf::from(name)
    } else if out.is_dir() || raw.ends_with('/') || raw.ends_with('\\') {
        out.join(name)
    } else {
        out.to_path_buf()
    };
    ensure!(!target.as_os_str().is_empty(), "输出路径为空");
    Ok(target)
}

fn replace_file(part: &Path, target: &Path, overwrite: bool) -> Result<()> {
    if !overwrite && target.exists() {
        bail!(
            "目标文件在传输期间出现：{}；已保留 {}",
            target.display(),
            part.display()
        );
    }
    #[cfg(unix)]
    {
        fs::rename(part, target)
            .with_context(|| format!("无法将 {} 落盘至 {}", part.display(), target.display()))
    }
    #[cfg(windows)]
    {
        replace_file_windows(part, target)
            .with_context(|| format!("无法将 {} 落盘至 {}", part.display(), target.display()))
    }
}

#[cfg(windows)]
fn replace_file_windows(part: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;

    let src: Vec<u16> = part.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    let delays_ms = [100u64, 200, 400];
    let mut attempt = 0;

    loop {
        let ok = unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
        if ok != 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        let retryable = matches!(
            err.raw_os_error(),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
        );
        if retryable && attempt < delays_ms.len() {
            thread::sleep(Duration::from_millis(delays_ms[attempt]));
            attempt += 1;
            continue;
        }
        return Err(err);
    }
}

fn part_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}
