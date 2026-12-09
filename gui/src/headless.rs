use std::io::{self, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use ferry::{stats, Phase};

use crate::job::{JobEvent, JobHandle, JobOutcome, JobPoll};

pub struct SendArgs {
    pub file: PathBuf,
    pub connect: String,
    pub streams: u16,
}

pub struct RecvArgs {
    pub listen: String,
    pub out: PathBuf,
    pub force: bool,
}

pub fn run_send(args: SendArgs) -> Result<()> {
    if !args.file.is_file() {
        bail!("文件不存在或不是普通文件：{}", args.file.display());
    }
    println!(
        "ferry-gui: sending {} to {} ({} streams)",
        args.file.display(),
        args.connect,
        args.streams
    );
    io::stdout().flush().ok();
    let job = JobHandle::spawn_send(&args.file, &args.connect, args.streams)
        .context("无法启动发送线程")?;
    let mut last_bucket = 0u8;
    loop {
        match job.poll() {
            JobPoll::Event(JobEvent::Progress(event)) => {
                let bucket = percent_bucket(event.done, event.total);
                if bucket > last_bucket {
                    last_bucket = bucket;
                    println!(
                        "ferry-gui: progress {}%  {} / {}",
                        bucket,
                        stats::human_bytes(event.done),
                        stats::human_bytes(event.total)
                    );
                    io::stdout().flush().ok();
                }
            }
            JobPoll::Event(JobEvent::Finished(result)) => {
                let outcome = result?;
                let JobOutcome::Send(summary) = outcome else {
                    bail!("发送线程返回了错误的摘要");
                };
                println!("ferry-gui: sent {}", summary.file_name);
                println!("ferry-gui: bytes {}", summary.bytes);
                println!("ferry-gui: streams {}", summary.streams);
                let seconds = summary.elapsed.as_secs_f64().max(1e-9);
                println!(
                    "ferry-gui: speed {}",
                    stats::throughput(summary.bytes, summary.elapsed)
                );
                println!("ferry-gui: seconds {seconds:.3}");
                println!("ferry-gui: sha256 {}", stats::hex32(&summary.sha256));
                println!("ferry-gui: receiver_verified {}", summary.receiver_verified);
                io::stdout().flush().ok();
                return Ok(());
            }
            JobPoll::Empty => thread::sleep(Duration::from_millis(20)),
            JobPoll::Disconnected => bail!("后台发送线程意外退出"),
        }
    }
}

pub fn run_recv(args: RecvArgs) -> Result<()> {
    println!(
        "ferry-gui: saving into {} (overwrite: {})",
        args.out.display(),
        args.force
    );
    io::stdout().flush().ok();
    let job =
        JobHandle::spawn_recv(&args.out, &args.listen, args.force).context("无法启动接收线程")?;
    let mut last_bucket = 0u8;
    let mut listening_printed = false;
    let mut meta_printed = false;
    loop {
        match job.poll() {
            JobPoll::Event(JobEvent::Progress(event)) => {
                if let Some(addr) = event.bound_addr {
                    if !listening_printed {
                        println!("ferry-gui: listening on {addr}");
                        io::stdout().flush().ok();
                        listening_printed = true;
                    }
                }
                if !meta_printed && event.phase == Phase::Transferring {
                    if let Some(name) = event.file_name.as_deref() {
                        println!("ferry-gui: receiving {name} ({} bytes)", event.total);
                        io::stdout().flush().ok();
                        meta_printed = true;
                    }
                }
                let bucket = percent_bucket(event.done, event.total);
                if bucket > last_bucket {
                    last_bucket = bucket;
                    println!(
                        "ferry-gui: progress {}%  {} / {}",
                        bucket,
                        stats::human_bytes(event.done),
                        stats::human_bytes(event.total)
                    );
                    io::stdout().flush().ok();
                }
            }
            JobPoll::Event(JobEvent::Finished(result)) => {
                let outcome = result?;
                let JobOutcome::Recv(summary) = outcome else {
                    bail!("接收线程返回了错误的摘要");
                };
                println!("ferry-gui: received {}", summary.target.display());
                println!("ferry-gui: bytes {}", summary.bytes);
                println!("ferry-gui: streams {}", summary.streams);
                let seconds = summary.elapsed.as_secs_f64().max(1e-9);
                println!(
                    "ferry-gui: speed {}",
                    stats::throughput(summary.bytes, summary.elapsed)
                );
                println!("ferry-gui: seconds {seconds:.3}");
                println!("ferry-gui: sha256 {}", stats::hex32(&summary.sha256));
                println!("ferry-gui: verified {}", summary.verified);
                io::stdout().flush().ok();
                return Ok(());
            }
            JobPoll::Empty => thread::sleep(Duration::from_millis(20)),
            JobPoll::Disconnected => bail!("后台接收线程意外退出"),
        }
    }
}

fn percent_bucket(done: u64, total: u64) -> u8 {
    let Some(percent) = done
        .min(total)
        .checked_mul(100)
        .and_then(|value| value.checked_div(total))
    else {
        return 0;
    };
    ((u8::try_from(percent).unwrap_or(100)) / 25) * 25
}
