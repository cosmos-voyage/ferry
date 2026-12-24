use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use socket2::SockRef;

use super::{
    cancelled, CancelToken, Phase, ProgressCallback, ProgressEvent, SendSummary, TransferCancelled,
};
use crate::checksum;
use crate::protocol::{self, Hello, MsgType};
use crate::zerocopy;

pub const DEFAULT_CHUNK_SIZE: u32 = 4 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(120);
const ACK_TIMEOUT: Duration = Duration::from_secs(120);
const ACK_POLL_TIMEOUT: Duration = Duration::from_millis(500);
const SOCKET_BUFFER_SIZE: usize = 4 * 1024 * 1024;
const PROGRESS_STEP: u64 = 4 * 1024 * 1024;

struct SendCtx {
    path: PathBuf,
    base_hello: Hello,
    file_size: u64,
    chunk_size: u64,
    chunk_count: u64,
    next: AtomicU64,
    sent: AtomicU64,
    abort: AtomicBool,
    cancel: CancelToken,
    progress: ProgressCallback,
    transfer_started: Instant,
    sockets: Mutex<Vec<TcpStream>>,
    first_error: Mutex<Option<anyhow::Error>>,
}

impl SendCtx {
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
    path: &Path,
    connect: &str,
    streams: u16,
    progress: ProgressCallback,
    cancel: CancelToken,
) -> Result<SendSummary> {
    let overall_started = Instant::now();
    ensure!(
        (1..=protocol::MAX_STREAMS).contains(&streams),
        "stream 数量必须在 1..={} 之间",
        protocol::MAX_STREAMS
    );
    let metadata =
        fs::metadata(path).with_context(|| format!("无法读取文件：{}", path.display()))?;
    ensure!(metadata.is_file(), "不是普通文件：{}", path.display());
    let file_size = metadata.len();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .with_context(|| format!("文件名必须是合法 UTF-8：{}", path.display()))?
        .to_string();
    protocol::validate_file_name(&file_name)?;

    let chunk_size = DEFAULT_CHUNK_SIZE as u64;
    let chunk_count = file_size.div_ceil(chunk_size);

    let hash_started = Instant::now();
    {
        let mut event = ProgressEvent::new(Phase::Hashing, 0, file_size, Duration::ZERO);
        event.file_name = Some(file_name.clone());
        event.stream_total = Some(streams);
        event.chunk_size = Some(DEFAULT_CHUNK_SIZE);
        progress(event);
    }
    let mut last_hash_report = 0u64;
    let sha256 = checksum::sha256_file_with_progress(path, &cancel, |done| {
        if done == file_size || done - last_hash_report >= PROGRESS_STEP {
            last_hash_report = done;
            let mut event =
                ProgressEvent::new(Phase::Hashing, done, file_size, hash_started.elapsed());
            event.file_name = Some(file_name.clone());
            event.stream_total = Some(streams);
            event.chunk_size = Some(DEFAULT_CHUNK_SIZE);
            progress(event);
        }
    })
    .context("计算 SHA-256 失败")?;
    {
        let mut event =
            ProgressEvent::new(Phase::Hashing, file_size, file_size, hash_started.elapsed());
        event.file_name = Some(file_name.clone());
        event.stream_total = Some(streams);
        event.chunk_size = Some(DEFAULT_CHUNK_SIZE);
        progress(event);
    }

    let addrs: Vec<SocketAddr> = connect
        .to_socket_addrs()
        .with_context(|| format!("无法解析地址：{connect}"))?
        .collect();
    ensure!(!addrs.is_empty(), "地址没有可用结果：{connect}");
    {
        let mut event = ProgressEvent::new(Phase::Connecting, 0, file_size, Duration::ZERO);
        event.peer = Some(addrs[0]);
        event.file_name = Some(file_name.clone());
        event.stream_total = Some(streams);
        event.chunk_size = Some(DEFAULT_CHUNK_SIZE);
        event.sha256 = Some(sha256);
        progress(event);
    }

    let mut connections = Vec::with_capacity(streams as usize);
    for index in 0..streams {
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        let stream =
            connect_any(&addrs).with_context(|| format!("建立第 {} 条连接失败", index + 1))?;
        stream.set_nodelay(true).context("设置 TCP_NODELAY 失败")?;
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .context("设置写入超时失败")?;
        let sock = SockRef::from(&stream);
        let _ = sock.set_send_buffer_size(SOCKET_BUFFER_SIZE);
        connections.push(stream);
    }

    let ack_stream = connections.first().and_then(|stream| {
        let clone = stream.try_clone().ok()?;
        clone.set_read_timeout(Some(ACK_POLL_TIMEOUT)).ok()?;
        Some(clone)
    });
    let shutdown_sockets = connections
        .iter()
        .filter_map(|stream| stream.try_clone().ok())
        .collect();

    let ctx = Arc::new(SendCtx {
        path: path.to_path_buf(),
        base_hello: Hello {
            file_name: file_name.clone(),
            file_size,
            sha256,
            stream_total: streams,
            stream_index: 0,
            chunk_size: DEFAULT_CHUNK_SIZE,
        },
        file_size,
        chunk_size,
        chunk_count,
        next: AtomicU64::new(0),
        sent: AtomicU64::new(0),
        abort: AtomicBool::new(false),
        cancel,
        progress: Arc::clone(&progress),
        transfer_started: Instant::now(),
        sockets: Mutex::new(shutdown_sockets),
        first_error: Mutex::new(None),
    });

    {
        let mut event = ProgressEvent::new(Phase::Transferring, 0, file_size, Duration::ZERO);
        event.file_name = Some(file_name.clone());
        event.stream_total = Some(streams);
        event.chunk_size = Some(DEFAULT_CHUNK_SIZE);
        event.sha256 = Some(sha256);
        progress(event);
    }

    let mut handles = Vec::with_capacity(streams as usize);
    for (index, stream) in connections.into_iter().enumerate() {
        let ctx = Arc::clone(&ctx);
        handles.push(thread::spawn(move || {
            send_worker(stream, index as u16, &ctx)
        }));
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
            ctx.record_error(anyhow::anyhow!("发送线程 panic"));
        }
    }
    let elapsed = ctx.transfer_started.elapsed();
    let first_error = ctx.first_error.lock().ok().and_then(|mut slot| slot.take());

    if ctx.cancel.load(Ordering::SeqCst) {
        return Err(cancelled());
    }
    if let Some(err) = first_error {
        return Err(err).context("发送失败");
    }

    let sent = ctx.sent.load(Ordering::Relaxed);
    ensure!(
        sent == file_size,
        "发送字节数不匹配：已发送 {sent}，文件大小 {file_size}"
    );

    {
        let mut event = ProgressEvent::new(Phase::Finalizing, file_size, file_size, elapsed);
        event.file_name = Some(file_name.clone());
        event.stream_total = Some(streams);
        event.chunk_size = Some(DEFAULT_CHUNK_SIZE);
        event.sha256 = Some(sha256);
        progress(event);
    }
    let receiver_verified = wait_for_ack(ack_stream, &ctx.cancel, ACK_TIMEOUT)?;

    Ok(SendSummary {
        file_name,
        bytes: file_size,
        streams,
        chunk_size: DEFAULT_CHUNK_SIZE,
        elapsed,
        total_elapsed: overall_started.elapsed(),
        sha256,
        receiver_verified,
    })
}

fn connect_any(addrs: &[SocketAddr]) -> Result<TcpStream> {
    let mut last_error = None;
    for addr in addrs {
        match TcpStream::connect_timeout(addr, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_error = Some((*addr, err)),
        }
    }
    match last_error {
        Some((addr, err)) => {
            Err(err).with_context(|| format!("连接 {addr} 失败（超时 {CONNECT_TIMEOUT:?}）"))
        }
        None => bail!("没有可连接的地址"),
    }
}

fn send_worker(mut stream: TcpStream, index: u16, ctx: &SendCtx) {
    if let Err(err) = send_worker_inner(&mut stream, index, ctx) {
        ctx.record_error(err);
        ctx.abort.store(true, Ordering::SeqCst);
        ctx.shutdown_sockets();
    }
}

fn send_worker_inner(stream: &mut TcpStream, index: u16, ctx: &SendCtx) -> Result<()> {
    let mut hello = ctx.base_hello.clone();
    hello.stream_index = index;
    let payload = hello.encode()?;
    protocol::FrameHeader::new(protocol::MsgType::Hello, hello.payload_len())?
        .write_to(stream)
        .context("发送 HELLO 帧头失败")?;
    stream.write_all(&payload).context("发送 HELLO 负载失败")?;

    let mut file =
        File::open(&ctx.path).with_context(|| format!("无法打开文件：{}", ctx.path.display()))?;
    let mut sendfile_ok = true;
    let mut fallback_buf = Vec::new();
    loop {
        if ctx.cancel.load(Ordering::SeqCst) {
            return Err(TransferCancelled.into());
        }
        if ctx.abort.load(Ordering::Relaxed) {
            bail!("流 #{index} 因其他流出错而中止");
        }
        let chunk_index = ctx.next.fetch_add(1, Ordering::SeqCst);
        if chunk_index >= ctx.chunk_count {
            protocol::write_done(stream).context("发送 DONE 失败")?;
            break;
        }
        let offset = chunk_index * ctx.chunk_size;
        let len = ctx.chunk_size.min(ctx.file_size - offset);
        let prefix = protocol::encode_chunk_prefix(offset, len)?;
        stream.write_all(&prefix).context("发送 CHUNK 帧头失败")?;
        zerocopy::send_file_range(
            stream,
            &mut file,
            offset,
            len,
            &mut sendfile_ok,
            &mut fallback_buf,
        )
        .with_context(|| format!("发送 chunk 失败（流 #{index}，offset={offset}，长度={len}）"))?;
        let done = ctx.sent.fetch_add(len, Ordering::Relaxed) + len;
        let mut event = ProgressEvent::new(
            Phase::Transferring,
            done,
            ctx.file_size,
            ctx.transfer_started.elapsed(),
        );
        event.stream_total = Some(ctx.base_hello.stream_total);
        (ctx.progress)(event);
    }
    stream.flush().context("刷新 socket 失败")?;
    Ok(())
}

fn wait_for_ack(
    mut stream: Option<TcpStream>,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<bool> {
    let Some(stream) = stream.as_mut() else {
        return Ok(false);
    };
    let deadline = Instant::now() + timeout;
    let mut header = [0u8; protocol::HEADER_LEN];
    let mut filled = 0;
    while filled < header.len() {
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        match stream.read(&mut header[filled..]) {
            Ok(0) => return Ok(false),
            Ok(n) => filled += n,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if Instant::now() >= deadline {
                    return Ok(false);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Ok(false),
        }
    }
    Ok(match protocol::FrameHeader::decode(&header) {
        Ok(frame) => frame.msg_type == MsgType::Ack && frame.payload_len == 0,
        Err(_) => false,
    })
}
