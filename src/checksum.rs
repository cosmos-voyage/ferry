use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

pub const HASH_BUFFER_SIZE: usize = 1024 * 1024;

pub fn sha256_file_with_progress<F>(
    path: &Path,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<[u8; 32]>
where
    F: FnMut(u64),
{
    let mut file = File::open(path).with_context(|| format!("无法打开文件：{}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUFFER_SIZE];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(crate::transfer::cancelled());
        }
        let n = file
            .read(&mut buf)
            .with_context(|| format!("读取文件失败：{}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        on_progress(done);
    }
    Ok(hasher.finalize().into())
}
