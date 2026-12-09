mod cli;
mod progress_cli;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use anyhow::Result;
use cli::Command;
use ferry::{recv_to, send_file, CancelToken, ProgressCallback};

fn main() -> Result<()> {
    let cli = cli::parse();
    match cli.command {
        Command::Send {
            file,
            connect,
            streams,
        } => {
            let reporter = Arc::new(progress_cli::SendReporter::new(&file, &connect));
            let progress: ProgressCallback = {
                let reporter = Arc::clone(&reporter);
                Arc::new(move |event| reporter.event(event))
            };
            let cancel: CancelToken = Arc::new(AtomicBool::new(false));
            let result = send_file(&file, &connect, streams, progress, cancel);
            reporter.finish();
            let summary = result?;
            progress_cli::print_send_summary(&summary);
            Ok(())
        }
        Command::Recv { listen, out, force } => {
            let out = out.unwrap_or_else(|| PathBuf::from("."));
            let reporter = Arc::new(progress_cli::RecvReporter::new());
            let progress: ProgressCallback = {
                let reporter = Arc::clone(&reporter);
                Arc::new(move |event| reporter.event(event))
            };
            let cancel: CancelToken = Arc::new(AtomicBool::new(false));
            let result = recv_to(&out, &listen, force, progress, cancel);
            reporter.finish();
            let summary = result?;
            progress_cli::print_recv_summary(&summary);
            Ok(())
        }
    }
}
