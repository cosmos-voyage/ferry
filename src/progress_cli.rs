use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ferry::stats;
use ferry::{Phase, ProgressEvent, RecvSummary, SendSummary};
use indicatif::{ProgressBar, ProgressStyle};

pub struct SendReporter {
    path: PathBuf,
    connect: String,
    state: Mutex<SendState>,
}

#[derive(Default)]
struct SendState {
    hash_bar: Option<ProgressBar>,
    sha_printed: bool,
    connect_printed: bool,
    transfer_bar: Option<ProgressBar>,
}

impl SendReporter {
    pub fn new(path: &Path, connect: &str) -> Self {
        Self {
            path: path.to_path_buf(),
            connect: connect.to_string(),
            state: Mutex::new(SendState::default()),
        }
    }

    pub fn event(&self, event: ProgressEvent) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match event.phase {
            Phase::Hashing => {
                if state.hash_bar.is_none() {
                    println!("正在计算 SHA-256：{}", self.path.display());
                    state.hash_bar = Some(progress_bar(event.total, "SHA-256"));
                }
                if let Some(bar) = &state.hash_bar {
                    bar.set_position(event.done);
                }
            }
            Phase::Connecting => {
                if let Some(bar) = state.hash_bar.take() {
                    bar.finish_and_clear();
                }
                if !state.sha_printed {
                    if let Some(sha256) = event.sha256 {
                        println!("SHA-256：{}", stats::hex32(&sha256));
                        state.sha_printed = true;
                    }
                }
                if !state.connect_printed {
                    let peer = event
                        .peer
                        .map(|addr| addr.to_string())
                        .unwrap_or_else(|| self.connect.clone());
                    let chunk = event
                        .chunk_size
                        .map(|size| stats::human_bytes(size as u64))
                        .unwrap_or_else(|| "?".to_string());
                    println!(
                        "正在连接 {peer}（{} 条流，chunk {chunk}）…",
                        event.stream_total.unwrap_or(0)
                    );
                    state.connect_printed = true;
                }
            }
            Phase::Transferring => {
                if let Some(bar) = &state.transfer_bar {
                    bar.set_position(event.done);
                } else {
                    let bar = progress_bar(event.total, "发送");
                    bar.set_position(event.done);
                    state.transfer_bar = Some(bar);
                }
            }
            Phase::Finalizing => {
                if let Some(bar) = &state.transfer_bar {
                    bar.set_position(event.total);
                }
            }
            Phase::Listening | Phase::Verifying => {}
        }
    }

    pub fn finish(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(bar) = state.hash_bar.take() {
            bar.finish_and_clear();
        }
        if let Some(bar) = state.transfer_bar.take() {
            bar.finish_and_clear();
        }
    }
}

pub struct RecvReporter {
    state: Mutex<RecvState>,
}

#[derive(Default)]
struct RecvState {
    meta_printed: bool,
    transfer_bar: Option<ProgressBar>,
    verify_bar: Option<ProgressBar>,
}

impl RecvReporter {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(RecvState::default()),
        }
    }

    pub fn event(&self, event: ProgressEvent) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match event.phase {
            Phase::Listening => {
                if let Some(addr) = event.bound_addr {
                    println!("ferry: listening on {addr}");
                    let _ = io::stdout().flush();
                }
            }
            Phase::Transferring => {
                if !state.meta_printed {
                    if let Some(name) = event.file_name.as_deref() {
                        println!(
                            "接收：{}（{}，{} 条流，chunk {}）",
                            name,
                            stats::human_bytes(event.total),
                            event.stream_total.unwrap_or(0),
                            event
                                .chunk_size
                                .map(|size| stats::human_bytes(size as u64))
                                .unwrap_or_else(|| "?".to_string())
                        );
                        state.meta_printed = true;
                    }
                }
                if let Some(bar) = &state.transfer_bar {
                    bar.set_position(event.done);
                } else {
                    let bar = progress_bar(event.total, "接收");
                    bar.set_position(event.done);
                    state.transfer_bar = Some(bar);
                }
            }
            Phase::Verifying => {
                if let Some(bar) = state.transfer_bar.take() {
                    bar.finish_and_clear();
                }
                if let Some(bar) = &state.verify_bar {
                    bar.set_position(event.done);
                } else {
                    let bar = progress_bar(event.total, "SHA-256");
                    bar.set_position(event.done);
                    state.verify_bar = Some(bar);
                }
            }
            Phase::Finalizing => {
                if let Some(bar) = &state.verify_bar {
                    bar.set_position(event.total);
                }
            }
            Phase::Hashing | Phase::Connecting => {}
        }
    }

    pub fn finish(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(bar) = state.transfer_bar.take() {
            bar.finish_and_clear();
        }
        if let Some(bar) = state.verify_bar.take() {
            bar.finish_and_clear();
        }
    }
}

pub fn print_send_summary(summary: &SendSummary) {
    println!("发送完成：{}", summary.file_name);
    println!("  大小：{}", stats::human_bytes(summary.bytes));
    println!(
        "  流数：{}（chunk {}）",
        summary.streams,
        stats::human_bytes(summary.chunk_size as u64)
    );
    println!("  耗时：{:.3} s", summary.elapsed.as_secs_f64());
    println!(
        "  平均吞吐：{}",
        stats::throughput(summary.bytes, summary.elapsed)
    );
}

pub fn print_recv_summary(summary: &RecvSummary) {
    println!("接收完成：{}", summary.target.display());
    println!("  大小：{}", stats::human_bytes(summary.bytes));
    println!("  流数：{}", summary.streams);
    println!("  传输耗时：{:.3} s", summary.elapsed.as_secs_f64());
    println!(
        "  平均吞吐：{}",
        stats::throughput(summary.bytes, summary.elapsed)
    );
    println!(
        "  总耗时（含校验）：{:.3} s",
        summary.total_elapsed.as_secs_f64()
    );
    println!("  SHA-256：{}", stats::hex32(&summary.sha256));
}

fn progress_bar(total: u64, prefix: &str) -> ProgressBar {
    let bar = ProgressBar::new(total);
    let style = ProgressStyle::with_template(
        "{spinner:.green} {prefix:>9} [{bar:32.cyan/blue}] {bytes}/{total_bytes} ({bytes_per_sec}, ETA {eta})",
    )
    .unwrap_or_else(|_| ProgressStyle::default_bar());
    bar.set_style(style.progress_chars("=>-"));
    bar.set_prefix(prefix.to_string());
    bar
}
