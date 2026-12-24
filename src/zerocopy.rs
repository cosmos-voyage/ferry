use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::TcpStream;

use anyhow::{bail, Context, Result};

pub const FALLBACK_BUFFER_SIZE: usize = 256 * 1024;

/// 发送文件区间。Linux 优先用 sendfile，失败或非 Linux 时回退 read/write。
///
/// `sendfile_ok` 是每条连接自己的能力标记：一旦内核/文件系统不支持，
/// 后续 chunk 直接走回退路径，避免反复触发同样的错误。
pub fn send_file_range(
    stream: &mut TcpStream,
    file: &mut File,
    offset: u64,
    len: u64,
    sendfile_ok: &mut bool,
    buf: &mut Vec<u8>,
) -> Result<()> {
    if len == 0 {
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    if *sendfile_ok {
        let (sent, supported) = try_sendfile(stream, file, offset, len)?;
        if !supported {
            *sendfile_ok = false;
        }
        if sent == len {
            return Ok(());
        }
        return fallback_send_range(stream, file, offset + sent, len - sent, buf);
    }

    #[cfg(not(target_os = "linux"))]
    let _ = sendfile_ok;

    fallback_send_range(stream, file, offset, len, buf)
}

#[cfg(target_os = "linux")]
fn try_sendfile(stream: &TcpStream, file: &File, offset: u64, len: u64) -> Result<(u64, bool)> {
    use std::os::fd::AsRawFd;

    let sock_fd = stream.as_raw_fd();
    let file_fd = file.as_raw_fd();
    let mut sent = 0u64;
    while sent < len {
        let mut off = (offset + sent) as libc::off_t;
        let remaining = (len - sent) as usize;
        let n = unsafe { libc::sendfile(sock_fd, file_fd, &mut off, remaining) };
        if n > 0 {
            sent += n as u64;
            continue;
        }
        if n == 0 {
            bail!("sendfile 在文件末尾提前返回 0");
        }
        let err = io::Error::last_os_error();
        match err.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(code) if sendfile_unsupported(code) => return Ok((sent, false)),
            _ => {
                return Err(err).with_context(|| {
                    format!(
                        "sendfile 失败（offset={}，剩余 {} 字节）",
                        offset + sent,
                        len - sent
                    )
                })
            }
        }
    }
    Ok((sent, true))
}

#[cfg(target_os = "linux")]
fn sendfile_unsupported(errno: i32) -> bool {
    matches!(
        errno,
        libc::ENOSYS | libc::EINVAL | libc::EXDEV | libc::EOPNOTSUPP | libc::EPERM
    )
}

fn fallback_send_range(
    stream: &mut TcpStream,
    file: &mut File,
    offset: u64,
    len: u64,
    buf: &mut Vec<u8>,
) -> Result<()> {
    file.seek(SeekFrom::Start(offset))
        .with_context(|| format!("定位文件失败（offset={offset}）"))?;
    if buf.len() < FALLBACK_BUFFER_SIZE {
        buf.resize(FALLBACK_BUFFER_SIZE, 0);
    }
    let mut remaining = len;
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = file
            .read(&mut buf[..want])
            .with_context(|| format!("读取文件失败（offset={offset}，剩余 {remaining}）"))?;
        if n == 0 {
            bail!("文件提前结束（offset={offset}，剩余 {remaining} 字节）");
        }
        stream
            .write_all(&buf[..n])
            .with_context(|| format!("写入 socket 失败（剩余 {remaining} 字节）"))?;
        remaining -= n as u64;
    }
    Ok(())
}

#[cfg(unix)]
pub fn write_all_at(file: &File, mut data: &[u8], mut offset: u64) -> Result<()> {
    use std::os::unix::fs::FileExt;

    while !data.is_empty() {
        match file.write_at(data, offset) {
            Ok(0) => bail!("pwrite 返回 0（offset={offset}）"),
            Ok(n) => {
                data = &data[n..];
                offset += n as u64;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("pwrite 写入失败（offset={offset}）"))
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn write_all_at(file: &File, mut data: &[u8], mut offset: u64) -> Result<()> {
    use std::os::windows::fs::FileExt;

    while !data.is_empty() {
        match file.seek_write(data, offset) {
            Ok(0) => bail!("pwrite 返回 0（offset={offset}）"),
            Ok(n) => {
                data = &data[n..];
                offset += n as u64;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("pwrite 写入失败（offset={offset}）"))
            }
        }
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
compile_error!("ferry 目前仅支持 Unix 与 Windows 平台");
