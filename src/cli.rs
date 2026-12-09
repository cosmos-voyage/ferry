use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "ferry",
    version,
    about = "多流 + 零拷贝的大文件快传工具（普通 TCP）",
    long_about = "ferry 通过多条并行 TCP 连接传输大文件：发送端用 work-stealing 分发 chunk，\nLinux 上使用 sendfile 零拷贝；接收端多线程 pwrite 到预分配文件，并用 SHA-256 校验完整性。"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// 发送文件到远端 ferry recv
    Send {
        /// 要发送的文件路径
        #[arg(value_name = "FILE")]
        file: PathBuf,

        /// 接收端地址，例如 192.168.1.10:9000
        #[arg(long, value_name = "HOST:PORT")]
        connect: String,

        /// 并行 TCP 连接（流）数量
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u16).range(1..=32))]
        streams: u16,
    },

    /// 接收文件并校验 SHA-256
    Recv {
        /// 监听地址，例如 0.0.0.0:9000；端口 0 表示随机端口
        #[arg(long, value_name = "ADDR:PORT")]
        listen: String,

        /// 输出目录或目标文件路径（默认当前目录，文件名取自元数据）
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,

        /// 覆盖已存在的目标文件（以及残留的 .part 文件）
        #[arg(long)]
        force: bool,
    },
}

pub fn parse() -> Cli {
    Cli::parse()
}
