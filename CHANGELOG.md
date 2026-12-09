# Changelog

本项目按语义化版本管理。CLI 参数与 `FRRY` 协议在 0.x 阶段尽量保持兼容。

## 0.2.0

### Added

- 原生桌面 GUI `ferry-gui`（egui/eframe，glow/OpenGL，无 WebView）：发送、接收、拖放、文件/目录选择、进度/速度/ETA、取消、SHA-256 徽章、打开所在文件夹。
- GUI 主题与中英文即时切换，配置持久化到平台配置目录；内嵌 Noto Sans CJK SC 字体。
- 接收端在 SHA-256 校验并成功落盘后回 ACK；发送端显示“接收端校验通过”。与 0.1 接收端互通时按“未确认”处理。
- 真实界面截图、GUI headless 互通测试、Linux/Windows/macOS CI 和发布产物打包。

### Changed

- 传输内核抽为库，CLI 与 GUI 共用 `send_file` / `recv_to` / `recv_to_wait`；CLI 行为和参数保持不变。
- 工作区拆分为根包 `ferry` 与 `gui` 包 `ferry-gui`。

## 0.1.0

### Added

- CLI `ferry send` / `ferry recv`，支持 1–32 条并行 TCP 流和 4 MiB chunk。
- 发送端 work-stealing 分发；Linux 使用 `sendfile(2)` 零拷贝，其他平台或不支持时回退 `read`/`write`。
- 接收端 `<name>.part` 预分配、多线程 `pwrite`/`seek_write`、chunk 去重与边界校验。
- 发送前和接收后整文件 SHA-256 校验；失败保留 `.part`。
- 文件名 basename 校验、中文/空格文件名、空文件、`--out` 目录或文件路径、`--force` 覆盖保护。
- CLI 进度、纯传输耗时/总耗时和平均吞吐摘要。
