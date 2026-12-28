use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Zh,
    En,
}

impl Lang {
    pub fn strings(self) -> &'static Strings {
        match self {
            Self::Zh => &ZH,
            Self::En => &EN,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Zh => Self::En,
            Self::En => Self::Zh,
        }
    }
}

pub struct Strings {
    pub app_tagline: &'static str,
    pub tab_send: &'static str,
    pub tab_receive: &'static str,
    pub theme_to_light: &'static str,
    pub theme_to_dark: &'static str,
    pub language_tooltip: &'static str,

    pub send_title: &'static str,
    pub send_subtitle: &'static str,
    pub drop_title: &'static str,
    pub drop_hint: &'static str,
    pub drop_hint_drag: &'static str,
    pub drop_replace: &'static str,
    pub file_size: &'static str,
    pub file_missing_hint: &'static str,
    pub target_addr: &'static str,
    pub target_placeholder: &'static str,
    pub target_help: &'static str,
    pub streams_label: &'static str,
    pub streams_unit: &'static str,
    pub streams_help: &'static str,
    pub start_send: &'static str,
    pub cancel_send: &'static str,
    pub cancelling: &'static str,

    pub recv_title: &'static str,
    pub recv_subtitle: &'static str,
    pub listen_label: &'static str,
    pub listen_placeholder: &'static str,
    pub listen_help: &'static str,
    pub save_to: &'static str,
    pub choose_dir: &'static str,
    pub overwrite_label: &'static str,
    pub overwrite_help: &'static str,
    pub start_recv: &'static str,
    pub stop_recv: &'static str,
    pub stopping: &'static str,
    pub local_addrs_title: &'static str,
    pub local_addrs_help: &'static str,
    pub copy: &'static str,
    pub copied_addr: &'static str,
    pub waiting_sender: &'static str,
    pub listening_at: &'static str,
    pub auto_port: &'static str,
    pub port_hint: &'static str,

    pub phase_hashing: &'static str,
    pub phase_connecting: &'static str,
    pub phase_listening: &'static str,
    pub phase_transferring: &'static str,
    pub phase_verifying: &'static str,
    pub phase_finalizing_send: &'static str,
    pub phase_finalizing_recv: &'static str,
    pub progress_line: &'static str,
    pub progress_line_short: &'static str,
    pub remaining: &'static str,

    pub send_done_title: &'static str,
    pub recv_done_title: &'static str,
    pub sha_verified_receiver: &'static str,
    pub sha_verified: &'static str,
    pub sha_unconfirmed: &'static str,
    pub sha_unconfirmed_help: &'static str,
    pub sha_label: &'static str,
    pub elapsed: &'static str,
    pub total_elapsed: &'static str,
    pub avg_speed: &'static str,
    pub open_folder: &'static str,
    pub path_label: &'static str,
    pub bytes_label: &'static str,

    pub error_title: &'static str,
    pub cancelled_title: &'static str,
    pub cancelled_send_message: &'static str,
    pub cancelled_recv_message: &'static str,
    pub err_target_exists: &'static str,
    pub err_part_exists: &'static str,
    pub err_sha_mismatch: &'static str,
    pub err_sha_mismatch_detail: &'static str,
    pub err_connection_refused: &'static str,
    pub err_addr_in_use: &'static str,
    pub err_permission: &'static str,
    pub err_not_found: &'static str,
    pub err_network: &'static str,
    pub err_generic: &'static str,
    pub err_invalid_addr: &'static str,
    pub err_file_missing: &'static str,
    pub err_dir_missing: &'static str,
    pub err_job_disconnected: &'static str,
    pub err_open_folder: &'static str,
    pub err_config_save: &'static str,
    pub err_config_load: &'static str,
    pub err_details: &'static str,

    pub drag_overlay_title: &'static str,
    pub drag_overlay_hint: &'static str,
    pub dialog_pick_file: &'static str,
    pub dialog_pick_dir: &'static str,
    pub config_footer: &'static str,
    pub version_line: &'static str,
}

pub const ZH: Strings = Strings {
    app_tagline: "多流大文件快传",
    tab_send: "发送",
    tab_receive: "接收",
    theme_to_light: "切换到浅色主题",
    theme_to_dark: "切换到深色主题",
    language_tooltip: "切换界面语言",

    send_title: "发送文件",
    send_subtitle: "通过多条 TCP 连接，把文件送到正在运行 ferry recv 的设备。",
    drop_title: "拖拽文件到窗口任意位置",
    drop_hint: "或点击这里选择文件",
    drop_hint_drag: "松开鼠标即可选择",
    drop_replace: "更换文件",
    file_size: "大小 {}",
    file_missing_hint: "文件不存在或无法读取",
    target_addr: "目标地址",
    target_placeholder: "例如 192.168.1.10:9000 或 :9000",
    target_help: "省略主机时默认连接 127.0.0.1；默认端口 9000。",
    streams_label: "并行流",
    streams_unit: "条",
    streams_help: "1–32 条 TCP 连接，默认 4 条。",
    start_send: "开始发送",
    cancel_send: "取消",
    cancelling: "正在取消…",

    recv_title: "接收文件",
    recv_subtitle: "等待发送端连接，校验 SHA-256 后再写入目标文件。",
    listen_label: "监听地址",
    listen_placeholder: "例如 0.0.0.0:9000",
    listen_help: "默认监听所有网卡的 9000 端口。",
    save_to: "保存到",
    choose_dir: "选择目录",
    overwrite_label: "允许覆盖",
    overwrite_help: "目标文件已存在时替换它；关闭时拒绝接收。",
    start_recv: "开始监听",
    stop_recv: "停止",
    stopping: "正在停止…",
    local_addrs_title: "本机可用地址",
    local_addrs_help: "把任意一个地址发给发送端，点击右侧按钮复制。",
    copy: "复制",
    copied_addr: "已复制：{}",
    waiting_sender: "等待发送端连接…",
    listening_at: "监听中：{}",
    auto_port: "自动分配",
    port_hint: "端口 0 会在启动后自动分配。",

    phase_hashing: "计算 SHA-256",
    phase_connecting: "连接接收端",
    phase_listening: "等待发送端",
    phase_transferring: "传输中",
    phase_verifying: "校验 SHA-256",
    phase_finalizing_send: "等待接收端校验",
    phase_finalizing_recv: "正在完成落盘",
    progress_line: "{} / {}  ·  {}  ·  {}",
    progress_line_short: "{} / {}  ·  {}",
    remaining: "剩余 {}",

    send_done_title: "发送完成",
    recv_done_title: "接收完成",
    sha_verified_receiver: "接收端 SHA-256 校验通过",
    sha_verified: "SHA-256 校验通过",
    sha_unconfirmed: "SHA-256 已计算，接收端未确认",
    sha_unconfirmed_help: "接收端为 0.1 版本时不发送 ACK；文件仍会由接收端独立校验后才落盘。",
    sha_label: "SHA-256",
    elapsed: "耗时",
    total_elapsed: "总耗时",
    avg_speed: "平均速度",
    open_folder: "打开所在文件夹",
    path_label: "路径",
    bytes_label: "大小",

    error_title: "传输失败",
    cancelled_title: "已取消",
    cancelled_send_message: "发送已取消，未发送完成的数据不会影响原文件。",
    cancelled_recv_message: "接收已停止。未完成的数据保留为 .part 文件，可稍后手动清理。",
    err_target_exists: "目标文件已存在：{}。开启“允许覆盖”后可替换。",
    err_part_exists: "目标目录已有未完成的临时文件：{}。开启“允许覆盖”后可重新接收。",
    err_sha_mismatch: "接收端 SHA-256 校验失败，文件没有落盘。",
    err_sha_mismatch_detail: "未完成数据保留在 {}",
    err_connection_refused: "无法连接接收端。请确认地址、端口、防火墙以及接收端是否已启动。",
    err_addr_in_use: "监听地址已被占用，请换一个端口。",
    err_permission: "没有权限访问目标文件或目录。",
    err_not_found: "目标路径不存在。",
    err_network: "网络连接中断或超时。",
    err_generic: "传输没有完成。",
    err_invalid_addr: "地址格式无效。示例：192.168.1.10:9000 或 :9000。",
    err_file_missing: "请选择存在的文件。",
    err_dir_missing: "请选择接收目录。",
    err_job_disconnected: "后台传输线程意外退出。",
    err_open_folder: "无法打开文件夹：{}",
    err_config_save: "配置保存失败：{}",
    err_config_load: "配置读取失败，已使用默认设置。",
    err_details: "技术详情：{}",

    drag_overlay_title: "松开以选择文件",
    drag_overlay_hint: "文件将作为发送任务",
    dialog_pick_file: "选择要发送的文件",
    dialog_pick_dir: "选择接收目录",
    config_footer: "配置：{}",
    version_line: concat!("ferry ", env!("CARGO_PKG_VERSION"), " · 普通 TCP · SHA-256"),
};

pub const EN: Strings = Strings {
    app_tagline: "Fast multi-stream large-file transfer",
    tab_send: "Send",
    tab_receive: "Receive",
    theme_to_light: "Switch to light theme",
    theme_to_dark: "Switch to dark theme",
    language_tooltip: "Switch language",

    send_title: "Send a file",
    send_subtitle: "Move a file to a device running ferry recv over parallel TCP streams.",
    drop_title: "Drop a file anywhere in this window",
    drop_hint: "or click here to choose a file",
    drop_hint_drag: "Release to select",
    drop_replace: "Change file",
    file_size: "Size {}",
    file_missing_hint: "File is missing or unreadable",
    target_addr: "Target address",
    target_placeholder: "e.g. 192.168.1.10:9000 or :9000",
    target_help: "When the host is omitted, 127.0.0.1 is used. Default port: 9000.",
    streams_label: "Parallel streams",
    streams_unit: "",
    streams_help: "1–32 TCP connections, 4 by default.",
    start_send: "Start sending",
    cancel_send: "Cancel",
    cancelling: "Cancelling…",

    recv_title: "Receive a file",
    recv_subtitle: "Wait for a sender, verify SHA-256, then atomically write the target file.",
    listen_label: "Listen address",
    listen_placeholder: "e.g. 0.0.0.0:9000",
    listen_help: "Listens on all interfaces at port 9000 by default.",
    save_to: "Save to",
    choose_dir: "Choose folder",
    overwrite_label: "Allow overwrite",
    overwrite_help: "Replace an existing target file. When off, incoming files are refused.",
    start_recv: "Start listening",
    stop_recv: "Stop",
    stopping: "Stopping…",
    local_addrs_title: "Addresses on this machine",
    local_addrs_help: "Share any address with the sender. Click Copy to put it on the clipboard.",
    copy: "Copy",
    copied_addr: "Copied {}",
    waiting_sender: "Waiting for the sender…",
    listening_at: "Listening on {}",
    auto_port: "automatic",
    port_hint: "Port 0 is assigned automatically when listening starts.",

    phase_hashing: "Hashing SHA-256",
    phase_connecting: "Connecting",
    phase_listening: "Waiting for sender",
    phase_transferring: "Transferring",
    phase_verifying: "Verifying SHA-256",
    phase_finalizing_send: "Waiting for receiver verification",
    phase_finalizing_recv: "Finalizing file",
    progress_line: "{} / {}  ·  {}  ·  {}",
    progress_line_short: "{} / {}  ·  {}",
    remaining: "{} left",

    send_done_title: "Sent",
    recv_done_title: "Received",
    sha_verified_receiver: "SHA-256 verified by receiver",
    sha_verified: "SHA-256 verified",
    sha_unconfirmed: "SHA-256 computed, receiver not confirmed",
    sha_unconfirmed_help: "ferry 0.1 receivers do not send an ACK. The receiver still verifies the file before renaming it.",
    sha_label: "SHA-256",
    elapsed: "Elapsed",
    total_elapsed: "Total time",
    avg_speed: "Avg speed",
    open_folder: "Open containing folder",
    path_label: "Path",
    bytes_label: "Size",

    error_title: "Transfer failed",
    cancelled_title: "Cancelled",
    cancelled_send_message: "Sending was cancelled. The source file was not modified.",
    cancelled_recv_message: "Receiving was stopped. Incomplete data remains in a .part file and can be removed manually.",
    err_target_exists: "The target file already exists: {}. Enable “Allow overwrite” to replace it.",
    err_part_exists: "An incomplete .part file already exists: {}. Enable “Allow overwrite” to receive again.",
    err_sha_mismatch: "SHA-256 verification failed on the receiver. The file was not finalized.",
    err_sha_mismatch_detail: "Incomplete data remains at {}",
    err_connection_refused: "Could not connect to the receiver. Check the address, port, firewall, and that the receiver is running.",
    err_addr_in_use: "The listen address is already in use. Try another port.",
    err_permission: "Permission denied for the target file or directory.",
    err_not_found: "The target path does not exist.",
    err_network: "The network connection was interrupted or timed out.",
    err_generic: "The transfer did not complete.",
    err_invalid_addr: "Invalid address. Example: 192.168.1.10:9000 or :9000.",
    err_file_missing: "Choose a file that exists.",
    err_dir_missing: "Choose a receive folder.",
    err_job_disconnected: "The background transfer thread exited unexpectedly.",
    err_open_folder: "Could not open the folder: {}",
    err_config_save: "Could not save configuration: {}",
    err_config_load: "Could not read configuration; defaults were used.",
    err_details: "Details: {}",

    drag_overlay_title: "Release to choose a file",
    drag_overlay_hint: "The file will be prepared as a send job",
    dialog_pick_file: "Choose a file to send",
    dialog_pick_dir: "Choose a receive folder",
    config_footer: "Config: {}",
    version_line: concat!("ferry ", env!("CARGO_PKG_VERSION"), " · plain TCP · SHA-256"),
};

pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    for arg in args {
        if let Some(index) = rest.find("{}") {
            out.push_str(&rest[..index]);
            out.push_str(arg);
            rest = &rest[index + 2..];
        } else {
            out.push_str(rest);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_replaces_sequential_placeholders() {
        assert_eq!(fill("{} / {} · {}", &["1", "2", "3"]), "1 / 2 · 3");
        assert_eq!(fill("no placeholder", &["x"]), "no placeholder");
    }

    #[test]
    fn both_tables_have_the_same_shape() {
        assert_eq!(ZH.app_tagline.is_empty(), EN.app_tagline.is_empty());
        assert!(!ZH.tab_send.is_empty());
        assert!(!EN.tab_send.is_empty());
    }
}
