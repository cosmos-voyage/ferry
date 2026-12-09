use std::io;

use ferry::transfer::{PartExists, ShaMismatch, TargetExists};

use crate::i18n::{fill, Strings};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Send,
    Recv,
}

pub struct Failure {
    kind: FailureKind,
    detail: Option<String>,
}

enum FailureKind {
    Cancelled(Direction),
    TargetExists(String),
    PartExists(String),
    ShaMismatch(String),
    ConnectionRefused,
    AddrInUse,
    PermissionDenied,
    NotFound,
    Network,
    InvalidAddr,
    FileMissing,
    DirMissing,
    JobDisconnected,
    Generic,
}

pub struct FailureView {
    pub title: &'static str,
    pub message: String,
    pub detail: Option<String>,
    pub cancelled: bool,
}

impl Failure {
    pub fn classify(err: &anyhow::Error, direction: Direction) -> Self {
        if ferry::is_cancelled(err) {
            return Self {
                kind: FailureKind::Cancelled(direction),
                detail: None,
            };
        }
        for cause in err.chain() {
            if let Some(exists) = cause.downcast_ref::<TargetExists>() {
                return Self::typed(FailureKind::TargetExists(exists.0.display().to_string()));
            }
            if let Some(exists) = cause.downcast_ref::<PartExists>() {
                return Self::typed(FailureKind::PartExists(exists.0.display().to_string()));
            }
            if let Some(mismatch) = cause.downcast_ref::<ShaMismatch>() {
                return Self::typed(FailureKind::ShaMismatch(
                    mismatch.part.display().to_string(),
                ));
            }
        }

        let full = format!("{err:#}");
        let lower = full.to_lowercase();
        if full.contains("无法解析地址")
            || full.contains("地址没有可用结果")
            || lower.contains("invalid socket address")
            || lower.contains("failed to lookup address information")
            || lower.contains("invalid ip address")
        {
            return Self::typed(FailureKind::InvalidAddr);
        }

        if let Some(io_err) = err
            .chain()
            .find_map(|cause| cause.downcast_ref::<io::Error>())
        {
            let kind = match io_err.kind() {
                io::ErrorKind::ConnectionRefused => FailureKind::ConnectionRefused,
                io::ErrorKind::AddrInUse => FailureKind::AddrInUse,
                io::ErrorKind::PermissionDenied => FailureKind::PermissionDenied,
                io::ErrorKind::NotFound => FailureKind::NotFound,
                io::ErrorKind::TimedOut
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::UnexpectedEof
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::NotConnected => FailureKind::Network,
                _ => FailureKind::Generic,
            };
            return Self {
                kind,
                detail: Some(full),
            };
        }

        Self {
            kind: FailureKind::Generic,
            detail: Some(full),
        }
    }

    pub fn invalid_addr(detail: Option<String>) -> Self {
        Self {
            kind: FailureKind::InvalidAddr,
            detail,
        }
    }

    pub fn file_missing() -> Self {
        Self::typed(FailureKind::FileMissing)
    }

    pub fn dir_missing() -> Self {
        Self::typed(FailureKind::DirMissing)
    }

    pub fn job_disconnected() -> Self {
        Self::typed(FailureKind::JobDisconnected)
    }

    pub fn generic(detail: String) -> Self {
        Self {
            kind: FailureKind::Generic,
            detail: Some(detail),
        }
    }

    fn typed(kind: FailureKind) -> Self {
        Self { kind, detail: None }
    }

    pub fn view(&self, s: &Strings) -> FailureView {
        match &self.kind {
            FailureKind::Cancelled(Direction::Send) => FailureView {
                title: s.cancelled_title,
                message: s.cancelled_send_message.to_owned(),
                detail: None,
                cancelled: true,
            },
            FailureKind::Cancelled(Direction::Recv) => FailureView {
                title: s.cancelled_title,
                message: s.cancelled_recv_message.to_owned(),
                detail: None,
                cancelled: true,
            },
            FailureKind::TargetExists(path) => FailureView {
                title: s.error_title,
                message: fill(s.err_target_exists, &[path]),
                detail: None,
                cancelled: false,
            },
            FailureKind::PartExists(path) => FailureView {
                title: s.error_title,
                message: fill(s.err_part_exists, &[path]),
                detail: None,
                cancelled: false,
            },
            FailureKind::ShaMismatch(part) => FailureView {
                title: s.error_title,
                message: format!(
                    "{}\n{}",
                    s.err_sha_mismatch,
                    fill(s.err_sha_mismatch_detail, &[part])
                ),
                detail: None,
                cancelled: false,
            },
            FailureKind::ConnectionRefused => FailureView::simple(s, s.err_connection_refused),
            FailureKind::AddrInUse => FailureView::simple(s, s.err_addr_in_use),
            FailureKind::PermissionDenied => FailureView::simple(s, s.err_permission),
            FailureKind::NotFound => FailureView::simple(s, s.err_not_found),
            FailureKind::Network => FailureView::simple(s, s.err_network),
            FailureKind::InvalidAddr => FailureView::simple(s, s.err_invalid_addr),
            FailureKind::FileMissing => FailureView::simple(s, s.err_file_missing),
            FailureKind::DirMissing => FailureView::simple(s, s.err_dir_missing),
            FailureKind::JobDisconnected => FailureView::simple(s, s.err_job_disconnected),
            FailureKind::Generic => FailureView {
                title: s.error_title,
                message: s.err_generic.to_owned(),
                detail: self
                    .detail
                    .as_ref()
                    .map(|detail| fill(s.err_details, &[detail])),
                cancelled: false,
            },
        }
    }
}

impl FailureView {
    fn simple(s: &Strings, message: &'static str) -> Self {
        Self {
            title: s.error_title,
            message: message.to_owned(),
            detail: None,
            cancelled: false,
        }
    }
}
