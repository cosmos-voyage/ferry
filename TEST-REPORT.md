# ferry 0.2.0 测试报告

- 日期：2026-12-08
- 主机：Ubuntu 22.04.5 LTS，Linux 5.10.134-013.10.1.kangaroo.al8.x86_64，x86_64，4 vCPU，7 GiB RAM
- 工具链：rustc 1.99.1 (58cf8f9c3 2026-10-13)，cargo 1.99.1 (5f94df478 2026-08-27)
- 被测 Linux 二进制：
  - `target/release/ferry`：1,079,840 字节，ELF 64-bit PIE，stripped
  - `target/release/ferry-gui`：25,175,024 字节，ELF 64-bit PIE，stripped（内嵌 Noto Sans CJK SC）
- 被测 Windows GNU 二进制：
  - `ferry.exe`：1,024,512 字节，PE32+ console x86-64
  - `ferry-gui.exe`：23,430,656 字节，PE32+ console x86-64

0.2.0 将传输内核抽到 `ferry` 库，CLI 与 GUI 共用 `send_file` / `recv_to` / `recv_to_wait`；协议增加接收端校验完成后的 ACK。CLI 的参数、日志和退出码保持兼容。

## 静态检查与单元测试

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all --check` | 通过 |
| Linux clippy | `cargo clippy --workspace --all-targets -- -D warnings` | 通过，无警告 |
| Windows GNU clippy | `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` | 通过，无警告 |
| macOS x86_64 | `cargo check` + `cargo clippy --workspace --all-targets --target x86_64-apple-darwin -- -D warnings` | 通过，无警告 |
| macOS aarch64 | `cargo check` + `cargo clippy --workspace --all-targets --target aarch64-apple-darwin -- -D warnings` | 通过，无警告 |
| 单元测试 | `cargo test --workspace` | 16 passed, 0 failed（核心 12 + GUI 4） |

核心单测覆盖帧头/HELLO/ACK 编解码、截断与超长负载、非法 magic/version/type、文件名穿越、流索引与 chunk 大小边界、chunk offset 编码。GUI 单测覆盖配置 TOML 往返、流数越界回退、中英文表结构一致性和占位符替换。

## CLI 回归（0.2.0）

`./scripts/e2e.sh` 一次完整运行 **10/10 通过**。

测试文件：256 MiB（268,435,456 字节）随机数据，SHA-256：

`ee56942daccae029b3a7178f76fa3fbb8efd76f3e41a69e678f569bf80568af1`

| 用例 | 结果 | 证据 |
| --- | --- | --- |
| 1 流 256 MiB | 通过 | send_rc=0, recv_rc=0，SHA 一致，1.78 / 1.78 GB/s，wall 0.508 s |
| 4 流 256 MiB | 通过 | SHA 一致，2.49 / 2.49 GB/s，wall 0.478 s |
| 8 流 256 MiB | 通过 | SHA 一致，2.44 / 2.07 GB/s，wall 0.500 s |
| 空文件 | 通过 | 0 字节，SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 中文/空格文件名 | 通过 | `测试 数据.bin`，SHA-256 `3eb01a9cb8730cc21b7f200fba88d65cfe9a715f5171e66afb0e76f7f34383f9` |
| `--out` 指定文件名 | 通过 | 文件落在 `renamed-target.bin`，SHA 一致 |
| 无 `--force` 覆盖保护 | 通过 | send_rc=1，recv_rc=1；原文件未变，未生成 `.part` |
| `--force` 覆盖 | 通过 | send_rc=0，recv_rc=0，SHA 一致 |
| `--streams 33` | 通过 | clap 拒绝，退出码 2 |
| 发送端中断 | 通过 | 接收端 10 s 内非零退出，未挂死，保留 `.part` |

> 吞吐为 ferry 统计的纯传输速率，不含发送前哈希和接收后校验；localhost + page cache 环境，波动大，不代表真实网卡性能。

## GUI 与 CLI 互通

`./scripts/gui-e2e.sh` 生成 64 MiB 中文名文件（SHA-256 `38bea4e8364b8685be0d4cd965b6471e34020d18bfccb298d166b3b5afa59e03`），**3/3 通过**：

| 方向 | 结果 | 证据 |
| --- | --- | --- |
| GUI headless send → CLI recv | 通过 | send_rc=0, recv_rc=0，SHA 一致，接收端 ACK `receiver_verified=true` |
| CLI send → GUI headless recv | 通过 | 双方 rc=0，SHA 一致，接收端确认 `verified=true` |
| GUI headless ↔ GUI headless | 通过 | 双方 rc=0，SHA 一致，发送端 ACK、接收端校验均为 true |

headless 模式复用 GUI 的后台任务、进度回调、取消令牌和 `ferry` 传输库，只是把状态打印到 stdout；正式 GUI 使用同一代码路径。

## 真实 GUI 交互

在 Xvfb `:99`（1200×900）下运行 `ferry-gui` 0.2.0，窗口 940×820，用 xdotool 驱动、ImageMagick `import` 抓取真实窗口：

- 预选 64 MiB 中文名文件后点击“开始发送”，CLI 接收端成功落盘，SHA-256 `2ea263647be3293d54d82fe6a01621b442504f22c2d2e22b9c72d6cf0e1a3b95` 与源一致；发送完成卡片显示“SHA-256 verified by receiver”。
- 完成卡片自动滚动到可视区域，耗时、总耗时、平均速度与 SHA-256 均正常渲染。
- 键盘 `Ctrl+T` / `Ctrl+L` 切换主题和语言，配置即时写入；修改目标地址、流数后重启进程，值从 `config.toml` 恢复。测试使用 `XDG_CONFIG_HOME=/tmp/ferry-shots/config`，实际路径为 `/tmp/ferry-shots/config/ferry/config.toml`；正常 Linux 路径为 `~/.config/ferry/config.toml`。

### 界面截图

均为真实运行窗口，未拼接、未修图；尺寸均为 940×820。位于 `docs/screenshots/`：

| 文件 | 组合 | 大小 | SHA-256 |
| --- | --- | --- | --- |
| `send-light-zh.png` | 发送 / 浅色 / 中文 | 57,196 B | `a0facbb10d44c6fdf4430a2df80c5e0a311f6757d3eab4c17c332b645fd9bc96` |
| `send-dark-en.png` | 发送 / 深色 / 英文 | 56,554 B | `84ce58e123be6c27da0f0ab8c9ea21d08f363cfbabb64303ddcb1da118bc69c8` |
| `receive-light-zh.png` | 接收 / 浅色 / 中文 | 68,917 B | `e3998438f0a5b29433d11b8f80486672922e160b6abd865952040267274d9874` |
| `receive-dark-en.png` | 接收 / 深色 / 英文 | 73,668 B | `0604380a60ea542060129816a91e5fb51e06db6ad2d582577aa3bfeae0774989` |
| `send-success-dark-en.png` | 发送完成 / 深色 / 英文 | 65,770 B | `effa4e75d47e15b0a5f8ee422d01b013aaba140385796b6dcd974f70dd36042f` |
| `wine-send-light-zh.png` | Wine 下 Windows GUI / 浅色 / 中文 | 58,223 B | `57f9dba06853b7d050e814b1e828df87d6f8763d73b208e8ee75e0de5390df5f` |

浅色调色板 `#FAF9F5` / `#1F1E1D` / `#D97757`，深色 `#1E1D1B` 暖灰配奶油色文字，圆角 10 px；截图与代码中的 `Visuals` 一致。

## Windows x86_64（交叉编译 + Wine）

- 目标：`x86_64-pc-windows-gnu`，链接器 mingw-w64 8.0.0。
- `file` 识别两个产物均为 `PE32+ executable (console) x86-64 (stripped to external PDB), for MS Windows`。
- 导入表只依赖系统 DLL：CLI 为 `kernel32`、`msvcrt`、`ntdll`、`ws2_32`、`bcryptprimitives` 等；GUI 另含 `user32`、`gdi32`、`opengl32`、`dwmapi`、`ole32`、`shell32` 等，无需随包分发 MinGW 运行库。
- 运行环境：Wine 11.0（WineHQ wine-stable-amd64 11.0.0.0），全新 64 位前缀，禁用 Mono/Gecko。

| 用例 | 结果 |
| --- | --- |
| `wine ferry.exe --version` | rc=0，`ferry 0.2.0` |
| `wine ferry-gui.exe --version` | rc=0，`ferry-gui 0.2.0` |
| Wine 下打开 GUI 窗口 | 成功渲染 940×820 发送页，中文与内嵌字体正常，配置路径显示 `C:\users\root\AppData\Roaming\ferry\config.toml` |
| Wine GUI headless send → Linux CLI recv（8 MiB，4 流） | 双方 rc=0，SHA-256 `5aa890fae5bbd6f573017a551e5001aba3931d078a026a24c890c9cebcbae433` 一致，`receiver_verified=true` |
| Linux CLI send → Wine GUI headless recv（8 MiB，4 流） | 双方 rc=0，SHA 同上，`verified=true` |

> Wine 只验证 Windows GNU 构建的可执行性、GUI 渲染和协议互通，不等同于真实 Windows 10/11 完整验证。产物未签名，SmartScreen 可能提示。

## macOS（仅源码层面）

本机为 Linux，**没有运行 macOS 产物**。已完成：

- `cargo check --workspace` 与 `cargo clippy --workspace --all-targets -- -D warnings` 在 `x86_64-apple-darwin`、`aarch64-apple-darwin` 两个目标上均通过。
- `.github/workflows/build.yml` 在 `macos-13`（x86_64）和 `macos-14`（aarch64）构建未签名 artifact，包含 `ferry` 与 `ferry-gui`。

macOS 无 Linux `sendfile` 路径，运行时走 `read`/`write` 回退；未签名产物首次运行需右键“打开”或 `xattr -d com.apple.quarantine`。

## 环境/测试限制

- loopback 数据受 page cache 影响，吞吐波动明显，不能外推为真实网卡吞吐。
- Windows 用 Wine 11 冒烟，未在真实 Windows 上运行；MSVC 构建仅在 CI 配置中定义，本机未执行。
- macOS 仅做交叉 `cargo check`/clippy，未在 macOS 上构建或运行。
- 拖放和系统文件选择器属于交互式路径，自动化只覆盖了预选文件、快捷键、地址/流数编辑和真实发送；截图与代码路径已核对，但未做拖放事件的自动化注入。
- 协议为明文、无认证、无断点续传；ACK 只表示接收端已完成校验和落盘，不是安全凭证。
