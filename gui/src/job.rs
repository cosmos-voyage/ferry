use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;

use ferry::{
    recv_to_wait, send_file, CancelToken, ProgressCallback, ProgressEvent, RecvSummary, SendSummary,
};

pub enum JobOutcome {
    Send(SendSummary),
    Recv(RecvSummary),
}

pub enum JobEvent {
    Progress(ProgressEvent),
    Finished(anyhow::Result<JobOutcome>),
}

pub enum JobPoll {
    Event(JobEvent),
    Empty,
    Disconnected,
}

pub struct JobHandle {
    rx: Receiver<JobEvent>,
    cancel: CancelToken,
    stopping: bool,
}

impl JobHandle {
    pub fn spawn_send(path: &Path, addr: &str, streams: u16) -> io::Result<Self> {
        let path = path.to_path_buf();
        let addr = addr.to_owned();
        Self::spawn("ferry-gui-send", move |progress, cancel| {
            send_file(&path, &addr, streams, progress, cancel).map(JobOutcome::Send)
        })
    }

    pub fn spawn_recv(dir: &Path, listen: &str, overwrite: bool) -> io::Result<Self> {
        let dir = dir.to_path_buf();
        let listen = listen.to_owned();
        Self::spawn("ferry-gui-recv", move |progress, cancel| {
            recv_to_wait(&dir, &listen, overwrite, progress, cancel).map(JobOutcome::Recv)
        })
    }

    fn spawn<F>(name: &str, run: F) -> io::Result<Self>
    where
        F: FnOnce(ProgressCallback, CancelToken) -> anyhow::Result<JobOutcome> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let cancel: CancelToken = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let progress_tx = tx.clone();
        thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                let progress: ProgressCallback = Arc::new(move |event| {
                    let _ = progress_tx.send(JobEvent::Progress(event));
                });
                let result = run(progress, worker_cancel);
                let _ = tx.send(JobEvent::Finished(result));
            })?;
        Ok(Self {
            rx,
            cancel,
            stopping: false,
        })
    }

    pub fn poll(&self) -> JobPoll {
        match self.rx.try_recv() {
            Ok(event) => JobPoll::Event(event),
            Err(TryRecvError::Empty) => JobPoll::Empty,
            Err(TryRecvError::Disconnected) => JobPoll::Disconnected,
        }
    }

    pub fn cancel(&mut self) {
        self.stopping = true;
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn stopping(&self) -> bool {
        self.stopping
    }
}
