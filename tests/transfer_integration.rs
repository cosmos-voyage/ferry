use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use ferry::transfer::{Phase, TargetExists};
use ferry::{recv_to, send_file};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ferry_it_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_payload(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| seed.wrapping_add((i % 251) as u8))
        .collect()
}

fn start_receiver(
    target: PathBuf,
    overwrite: bool,
) -> (
    std::net::SocketAddr,
    thread::JoinHandle<anyhow::Result<ferry::RecvSummary>>,
) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let handle = thread::spawn(move || {
        let tx = Arc::new(std::sync::Mutex::new(Some(tx)));
        let cb = Arc::new(move |ev: ferry::ProgressEvent| {
            if ev.phase == Phase::Listening {
                if let Some(addr) = ev.bound_addr {
                    if let Ok(mut guard) = tx.lock() {
                        if let Some(sender) = guard.take() {
                            let _ = sender.send(addr);
                        }
                    }
                }
            }
        });
        recv_to(&target, "127.0.0.1:0", overwrite, cb, cancel)
    });
    let addr = rx.recv().expect("receiver bound address");
    (addr, handle)
}

#[test]
fn loopback_multi_stream_transfer_and_overwrite() {
    let tmp = TempDir::new("overwrite");
    let src1 = tmp.0.join("src1.bin");
    let src2 = tmp.0.join("src2.bin");
    let dst = tmp.0.join("out.bin");

    let data1 = make_payload(1536 * 1024, 17);
    let data2 = make_payload(1024 * 1024 + 123, 99);
    fs::write(&src1, &data1).expect("write src1");
    fs::write(&src2, &data2).expect("write src2");

    let (addr1, recv1) = start_receiver(dst.clone(), false);
    let sent1 = send_file(
        &src1,
        &addr1.to_string(),
        4,
        Arc::new(|_| {}),
        Arc::new(AtomicBool::new(false)),
    )
    .expect("first send");
    let recvd1 = recv1.join().expect("recv1 join").expect("first recv");
    assert!(sent1.receiver_verified);
    assert!(recvd1.verified);
    assert_eq!(sent1.sha256, recvd1.sha256);
    assert_eq!(fs::read(&dst).expect("read dst1"), data1);

    let (addr2, recv2) = start_receiver(dst.clone(), true);
    let sent2 = send_file(
        &src2,
        &addr2.to_string(),
        4,
        Arc::new(|_| {}),
        Arc::new(AtomicBool::new(false)),
    )
    .expect("overwrite send");
    let recvd2 = recv2.join().expect("recv2 join").expect("overwrite recv");
    assert!(sent2.receiver_verified);
    assert!(recvd2.verified);
    assert_eq!(sent2.sha256, recvd2.sha256);
    assert_eq!(fs::read(&dst).expect("read dst2"), data2);
}

#[test]
fn loopback_rejects_existing_target_without_overwrite() {
    let tmp = TempDir::new("reject");
    let src = tmp.0.join("src.bin");
    let dst = tmp.0.join("existing.bin");
    fs::write(&src, make_payload(64 * 1024, 3)).expect("write src");
    fs::write(&dst, b"keep-me").expect("write dst");

    let (addr, recv) = start_receiver(dst.clone(), false);
    let _ = send_file(
        &src,
        &addr.to_string(),
        2,
        Arc::new(|_| {}),
        Arc::new(AtomicBool::new(false)),
    );
    let err = recv
        .join()
        .expect("recv join")
        .expect_err("expected TargetExists");
    assert!(err
        .chain()
        .any(|c| c.downcast_ref::<TargetExists>().is_some()));
    assert_eq!(fs::read(&dst).expect("read existing"), b"keep-me");
}
