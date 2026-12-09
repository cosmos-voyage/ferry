# ferry

`ferry` 是一个用 Rust 实现的多流大文件快传工具：发送端用多条并行 TCP 连接分摊工作，Linux 上通过 `sendfile(2)` 做零拷贝发送，接收端多线程 `pwrite` 到预分配文件，最后用整文件 SHA-256 校验完整性。0.2.0 起同时提供 CLI 和原生桌面 GUI（egui/eframe，无 WebView），二者共用同一套传输内核。

> **安全边界**：传输内容为明文，没有加密和身份认证。仅建议在可信局域网使用，不要直接暴露到公网。

| 发送（浅色，中文） | 接收（深色，英文） |
| --- | --- |
| ![发送界面](docs/screenshots/send-light-zh.png) | ![接收界面](docs/screenshots/receive-dark-en.png) |

更多截图（发送成功校验、Wine 下的 Windows GUI）见 [`docs/screenshots/`](docs/screenshots/)。

## 特性

- **一个工作区，两个二进制**：`ferry`（CLI，`send` / `recv`）和 `ferry-gui`（桌面 GUI），共用 `ferry` 库中的传输、校验和取消逻辑。
- **多流 + work-stealing**：默认 4 条 TCP 连接（1–32），全局原子计数器按需领取 4 MiB chunk，快的连接自然多干活。
- **Linux sendfile 零拷贝**：文件数据直接从 page cache 送进 socket；非 Linux、文件系统不支持或 sendfile 报错时自动回退到 `read`/`write`。
- **接收端预分配 + pwrite**：先创建 `<name>.part` 并 `set_len`，各连接按 offset 并发写入；收齐后重新计算 SHA-256，通过才 `rename` 为最终文件。
- **整文件完整性**：发送前计算 SHA-256 写入 HELLO，接收端校验后回 ACK（0.2 起）；发送端可显示“接收端校验通过”。
- **安全文件名**：只接受 basename，拒绝路径穿越；目标已存在时默认拒绝覆盖，可用 `--force` 或 GUI 的“允许覆盖”。
- **中文文件名**：空文件、UTF-8/中文/空格文件名均可正确处理；GUI 内嵌 Noto Sans CJK SC 字体。
- **GUI 体验**：拖放、文件/目录选择、主题与中英文即时切换、配置持久化、后台线程传输、进度/速度/ETA、取消、SHA 徽章、打开所在文件夹。
- **可诊断的进度**：显示哈希、连接、传输、校验、收尾阶段；CLI 同时报告纯传输耗时和总耗时。

## 快速开始

### GUI（Linux）

从源码构建后直接运行：

```bash
cargo build --release -p ferry-gui
./target/release/ferry-gui
```

也可以预选一个文件启动：

```bash
./target/release/ferry-gui ./big.iso
```

Linux 需要可用的 X11/Wayland 显示服务和 OpenGL 驱动；无 GPU 的环境可尝试 `LIBGL_ALWAYS_SOFTWARE=1`。

### GUI（Windows）

```powershell
cargo build --release -p ferry-gui
.\target\release\ferry-gui.exe
```

Windows 上直接运行 exe，无需安装；没有 `sendfile`，会走 `read`/`write` 回退，这是预期行为。未签名产物首次运行可能触发 SmartScreen，见[故障排查](#故障排查--faq)。

GUI 的基本流程：

1. **发送**：把文件拖进窗口，或点击拖放区选择文件；填写目标地址（默认 `:9000`，省略主机按 `127.0.0.1`）；选择 1–32 条流；点击“开始发送”。
2. **接收**：填写监听地址（默认 `0.0.0.0:9000`）和接收目录（首次默认 `~/Downloads`）；点击“开始监听”；把右侧列出的本机地址复制给发送端。
3. 传输中可取消；完成后可查看 SHA-256、耗时和平均速度；接收端可直接“打开所在文件夹”。

### CLI

接收端（先启动）：

```bash
cargo build --release -p ferry

# 监听所有网卡的 9000 端口，文件落到 /data/incoming/
./target/release/ferry recv --listen 0.0.0.0:9000 --out /data/incoming

# 端口 0：随机端口，启动日志会打印实际地址
./target/release/ferry recv --listen 127.0.0.1:0 --out /tmp/inbox

# 覆盖已有同名文件（以及残留的 .part）
./target/release/ferry recv --listen 0.0.0.0:9000 --out /data/incoming --force
```

发送端：

```bash
./target/release/ferry send ./big.iso --connect 192.168.1.20:9000
./target/release/ferry send ./big.iso --connect 192.168.1.20:9000 --streams 8
```

`--out` 的语义：

- 不存在或已存在的**目录**，或路径以 `/`（Windows 下也接受 `\`）结尾：视为目录，最终文件名为 HELLO 中的 basename。
- 其他非目录路径：视为目标文件路径，可直接改名。
- 不传 `--out`：写到当前目录。
- 缺失的父目录会自动创建。

参数：

| 子命令 | 参数 | 说明 |
| --- | --- | --- |
| `send` | `<FILE>` | 要发送的普通文件 |
| `send` | `--connect <HOST:PORT>` | 接收端地址，必填 |
| `send` | `--streams <N>` | 并行 TCP 流数量，默认 4，范围 1–32 |
| `recv` | `--listen <ADDR:PORT>` | 监听地址，必填；端口 0 表示随机端口 |
| `recv` | `--out <PATH>` | 输出目录或文件路径，默认当前目录 |
| `recv` | `--force` | 允许覆盖已存在的目标文件和 `.part` |

## 构建

需要 Rust stable（本项目在 rustc 1.99.1 上验证）。

### Linux

```bash
cargo build --release --workspace
./target/release/ferry --version
./target/release/ferry-gui --version
```

需要常规 C 工具链；`sendfile` 路径不需要额外依赖。GUI 使用 eframe/egui 的 `glow`（OpenGL）后端，不依赖 WebView。

### Windows

原生构建：

```powershell
cargo build --release --workspace
.\target\release\ferry.exe --version
.\target\release\ferry-gui.exe --version
```

在 Linux 上交叉编译 Windows GNU 版（需要 `x86_64-w64-mingw32-gcc`）：

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --workspace --target x86_64-pc-windows-gnu
```

产物为 `target/x86_64-pc-windows-gnu/release/ferry.exe` 和 `ferry-gui.exe`。

### macOS

```bash
cargo build --release --workspace
```

产物在 `target/release/ferry` 和 `target/release/ferry-gui`。macOS 没有 Linux 的 sendfile 路径，会走 `read`/`write` 回退：功能完整，但发送端多一次用户态拷贝，CPU 和峰值吞吐会受影响，多流仍然有效。未签名产物首次运行需右键“打开”，或：

```bash
xattr -d com.apple.quarantine ./target/release/ferry ./target/release/ferry-gui
```

本仓库的 CI 只做 macOS 交叉检查和未签名 artifact 构建，当前环境未实际运行 macOS 产物。

## 测试

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/e2e.sh
./scripts/gui-e2e.sh
```

- 单元测试覆盖帧头/HELLO/ACK 编解码、截断与超长负载、非法 magic/version/type、文件名穿越、流索引与 chunk 大小边界、chunk offset 编码，以及 GUI 配置序列化/越界回退和中英文表结构一致性。
- `scripts/e2e.sh` 生成 256 MiB 随机文件，用 1/4/8 条流传输并比对 SHA-256，同时覆盖空文件、中文文件名、`--out`、`--force`、`--streams 33` 和发送端中断。
- `scripts/gui-e2e.sh` 用 `ferry-gui --headless-send/--headless-recv` 跑 GUI→CLI、CLI→GUI、GUI↔GUI 三种本机互通，复用正式 GUI 的后台任务和传输库。
- 完整测试记录见 [TEST-REPORT.md](TEST-REPORT.md)。

## 架构

### 工作区

- `src/lib.rs`、`src/transfer/`：传输内核，暴露 `send_file` / `recv_to` / `recv_to_wait`，以及进度回调、取消令牌和摘要类型。
- `src/main.rs`、`src/progress_cli.rs`：CLI 参数解析、进度条和摘要输出。
- `gui/src/`：eframe 应用、配置、i18n、主题、失败分类和 headless 测试入口。
- `src/protocol.rs`：`FRRY` 二进制协议；`src/zerocopy.rs`：sendfile / read-write 回退和 `pwrite`。
- `scripts/`：CLI 与 GUI 的端到端脚本；`docs/screenshots/`：真实界面截图。

### 协议

所有整数为网络字节序（大端），帧头固定 12 字节：

| 字段 | 长度 | 说明 |
| --- | --- | --- |
| magic | 4 | ASCII `FRRY` |
| version | 2 | 当前为 1 |
| type | 1 | 1=HELLO，2=CHUNK，3=DONE，4=ACK |
| flags | 1 | 保留，当前为 0 |
| payload_len | 4 | 负载长度（u32） |

HELLO 携带文件名、文件大小、SHA-256、流总数、流索引和 chunk 大小；CHUNK 负载为 `offset: u64` + 数据；DONE 表示该流结束；ACK 无负载，只在第一条连接上发送。文件名必须是纯 basename，所有连接的 HELLO 元数据必须一致，chunk offset 必须按 chunk 大小对齐且不能重复。

### 多流与 work-stealing

发送端先计算整文件 SHA-256，建立 N 条连接，每条连接发送相同 HELLO（仅 `stream_index` 不同）。之后所有发送线程共享一个 `AtomicU64` 计数器：

```text
loop {
    i = next.fetch_add(1)
    if i >= chunk_count { send DONE; break }
    offset = i * chunk_size
    send CHUNK(offset, data)
}
```

快的连接会领取更多 chunk，不需要静态分片。接收端为每条连接开一个线程，读取 CHUNK 后按 offset `pwrite`；因此**文件内的写入顺序是交错的**（每个连接自身递增，但多条连接交错），不是单线程顺序写。

### 接收、校验与 ACK

1. HELLO 到达后校验文件名、流数量、chunk 大小，并检查所有连接元数据一致。
2. 检查目标是否已存在；无 `--force` 直接拒绝，不创建 `.part`。
3. 创建 `<name>.part` 并 `set_len(file_size)` 预分配（Linux 上是稀疏文件，不是物理 `fallocate`）。
4. 多线程 `pwrite`，用 chunk 标记数组防止重复，并校验 offset 对齐、chunk 长度和文件边界。
5. 所有流发送 DONE 后，检查字节数和 chunk 覆盖完整。
6. 重新流式计算 `.part` 的 SHA-256，与 HELLO 中的值比较。
7. 只有校验通过才 `rename` 为最终文件；失败或中断保留 `.part` 并返回非零退出码。
8. 0.2 起，校验并落盘成功后，接收端在第一条连接回一帧 ACK；发送端等待 ACK（最多 120 秒），显示“接收端校验通过”。对端为 0.1 时按“未确认”处理，协议向后兼容。

### sendfile 零拷贝条件

Linux 上每个 chunk 先写 20 字节 CHUNK 前缀，再调用 `sendfile(out_fd=socket, in_fd=file, offset, len)`，循环处理短写和 `EINTR`，文件数据不经过发送进程用户态缓冲区。若返回 `ENOSYS`/`EINVAL`/`EXDEV`/`EOPNOTSUPP`/`EPERM`，该连接标记为不支持，后续 chunk 走 `read` + `write`；其他 socket 错误直接报错，不会误降级。

macOS/Windows 没有 Linux sendfile，全部走 256 KiB 缓冲的 `read`/`write` 回退；功能一致，但多一次用户态拷贝。接收端在所有平台都使用 `pwrite`（Windows 为 `seek_write`）。

## 性能说明

- **loopback 参考**：本机 localhost 测试（256 MiB，page cache 预热）曾达到约 **2 GB/s** 量级；这不代表真实网卡性能，真实速度取决于链路、磁盘、CPU、RTT/丢包和并发数。
- **GUI 速度是阶段内累计平均**：进度卡的速度是 `done / elapsed`，取当前阶段（Hashing/Transferring/Verifying）的累计值，不是最近几秒的瞬时速度；Hashing/Verifying 阶段显示的不是网络吞吐。传输阶段启动慢、首 chunk 慢或磁盘短时卡顿会把 8.5% 处的数字压低，后面可能回升。
- **SHA 是两遍全量读**：发送前计算一次 SHA-256，接收端收完后重新计算一次；发送端还要读文件发送，接收端要写文件。端到端总耗时因此可能包含“发送前哈希 + 传输 + 接收后校验 + ACK”，但纯传输吞吐统计不含哈希和 ACK。
- **流数不是越多越好**：超过链路或磁盘并发能力后可能因锁竞争、上下文切换或 HDD 寻道而下降；建议从 4 开始，用 `--streams 1/4/8` 实测。
- **本次 3.3 MB/s 案例**：Windows ↔ Windows、Wi-Fi、SSD、2.95 GB 文件，传输到 8.5% 时约 3.3 MB/s（约 26 Mbps）。代码审查未发现能解释该量级的软件瓶颈，初判为 Wi-Fi/链路瓶颈；完整环境、证据、排查步骤和待办优化见 [docs/performance-notes-2026-12.md](docs/performance-notes-2026-12.md)。现场数据和复现进度跟踪在 issue [#1](https://github.com/cosmos-voyage/ferry/issues/1)。**注意**：如果该数字来自 Hashing/Verifying 阶段，应优先查磁盘/杀毒软件，而不是 Wi-Fi。

## 已知问题（Known Issues）

- **Windows 覆盖传输失败**：目标文件已存在且开启“允许覆盖”时，接收可能失败并只显示“流 #N 因其他流出错而中止”这类二次错误；收尾阶段还存在“先删目标再 rename”的非原子窗口。详见 issue [#2](https://github.com/cosmos-voyage/ferry/issues/2)。
- **Wi-Fi 下吞吐偏低（3.3 MB/s 案例）**：初步怀疑链路、测量阶段或磁盘/杀毒软件，尚缺现场 `iperf3`、单流和磁盘数据。详见 issue [#1](https://github.com/cosmos-voyage/ferry/issues/1)。

## 故障排查 / FAQ

遇到失败或明显异常时，先按 [`docs/diagnostics.md`](docs/diagnostics.md) 收集**发送端和接收端双方**的完整错误、阶段/百分比、磁盘空间和环境信息。只发 GUI 截图通常不足以定位多流传输的根因。

### Wi-Fi 下速度很慢，按什么顺序查？

1. **确认阶段**：GUI 显示的是 Hashing、Transferring 还是 Verifying？只有 Transferring 才是网络数据阶段；Hashing/Verifying 慢通常是磁盘读。
2. **看 Wi-Fi 链路**：Windows 执行 `netsh wlan show interfaces`，看无线电类型、信道、接收/发送速率、信号质量；优先用 5 GHz/6 GHz 或有线千兆对比。
3. **测纯链路**：一端 `iperf3 -s`，另一端 `iperf3 -c <peer> -t 30`，再测 `-P 4`；同时用 `ping`/`mtr` 看 RTT 和丢包。
4. **测单流**：CLI 用 `--streams 1` 与 `--streams 4` 对比；若单流也慢，基本可排除 work-stealing/多流实现。
5. **测本机 loopback**：同一台机器 `ferry recv --listen 127.0.0.1:9000` + `ferry send ... --connect 127.0.0.1:9000`。loopback 快而跨机慢，优先查网络。
6. **测磁盘**：复制同一个大文件，看本地读/写速度；任务管理器/资源监视器观察磁盘队列、网络和 CPU；Windows 可临时把测试目录加入 Defender 排除项对比。
7. **看完整摘要**：用 CLI 的 `平均吞吐`（纯传输）和 `总耗时（含校验）` 分开判断，避免用 GUI 8.5% 的累计值下结论。3.3 MB/s 案例的现场数据跟踪在 issue [#1](https://github.com/cosmos-voyage/ferry/issues/1)。

### 开启“允许覆盖”后接收失败，或提示“流 #N 因其他流出错而中止”？

这条错误通常是**二次错误**：某条流先失败（连接重置、写入/磁盘错误、杀毒软件锁定等），接收端随后关闭所有 socket，其他流才显示“因其他流出错而中止”。它不代表“允许覆盖”开关没有生效。

1. 同时看发送端和接收端的完整错误，以及失败时处于 Transferring 还是 Verifying/Finalizing。
2. 检查目标盘剩余空间：覆盖时旧文件和新的 `.part` 会同时存在，空间需求可能接近 2× 文件大小。
3. 检查目标文件是否被打印软件、预览器或杀毒软件占用，是否只读；当前收尾实现会先删除目标再 rename，被占用时会失败。
4. 先在副本/测试目录用 CLI 复现：接收端加 `--force`，发送端先用 `--streams 1`，再试 `--streams 4`。
5. 仍失败请按 [`docs/diagnostics.md`](docs/diagnostics.md) 收集双方日志，并附到 issue [#2](https://github.com/cosmos-voyage/ferry/issues/2)。

### Windows 提示 SmartScreen / 无法验证发布者

产物未做代码签名，首次运行可能提示“Windows 已保护你的电脑”。点击“更多信息 → 仍要运行”，或在校验来源后从 PowerShell 运行。不要为了绕过提示而关闭系统防护。

### macOS 提示无法验证开发者

未签名/未公证产物会被 Gatekeeper 拦截。右键应用/二进制选择“打开”，或执行：

```bash
xattr -d com.apple.quarantine ./ferry ./ferry-gui
```

### 配置在哪里？

- Linux：`~/.config/ferry/config.toml`
- Windows：`%APPDATA%\ferry\config.toml`
- macOS：`~/Library/Application Support/ferry/config.toml`

字段包括 `theme`、`language`、`send_addr`、`streams`、`recv_dir`；解析失败或越界会回退到安全默认值。

### 传输安全吗？

不安全。协议是明文，没有 TLS、加密、身份认证或防篡改；SHA-256 只用于完整性校验，不提供认证。只应在可信局域网使用，不要直接暴露到公网。需要加密/认证时，请等待 Roadmap 中的 TLS/QUIC 方案，或在可信隧道（如 WireGuard/SSH）内使用。

### 支持断点续传吗？

不支持。失败或中断会保留 `.part`，需要人工清理，或用 `--force` / GUI“允许覆盖”重新接收。Roadmap 中有断点续传计划。

### Windows 为什么没有 sendfile？会慢很多吗？

Windows 没有 Linux `sendfile(2)`，发送端按设计走 256 KiB 缓冲的 `read`/`write` 回退。功能、SHA 校验和多流不受影响；在高带宽链路上会多一次用户态拷贝，但 26 Mbps 这种量级下 CPU 拷贝不是瓶颈。

## 项目结构

```text
.
├── Cargo.toml              # workspace + ferry 包
├── src/
│   ├── lib.rs              # 库入口，导出传输 API
│   ├── main.rs             # CLI 入口
│   ├── protocol.rs         # FRRY 协议
│   ├── transfer/           # 发送/接收内核
│   ├── zerocopy.rs         # sendfile / read-write / pwrite
│   ├── checksum.rs         # SHA-256
│   └── progress_cli.rs     # CLI 进度与摘要
├── gui/
│   ├── Cargo.toml
│   └── src/                # eframe 应用、配置、i18n、主题、headless
├── assets/fonts/           # 内嵌 Noto Sans CJK SC
├── scripts/                # e2e.sh / gui-e2e.sh
├── docs/screenshots/       # 真实界面截图
├── docs/performance-notes-2026-12.md
├── docs/diagnostics.md     # 如何收集有效日志
├── .github/workflows/      # Linux/Windows/macOS CI
├── README.md
├── TEST-REPORT.md
├── CHANGELOG.md
├── LICENSE
├── LICENSE-MIT
└── LICENSE-NOTO-CJK.txt
```

## 已知限制与 Roadmap

**已知限制**

- 明文传输，无加密、无认证；ACK 只表示接收端完成校验和落盘，不是安全凭证。
- 无断点续传；一个接收端进程只服务一次传输；不支持多发送端聚合。
- 不保留权限、属主、mtime、符号链接等元数据，只传文件内容。
- Linux GUI 需要 X11/Wayland + OpenGL；Windows/macOS 产物未签名。
- 接收端写入是 4 MiB 粒度的多流 `pwrite`，HDD/SMR 上可能受寻道影响；Linux 的 `set_len` 是稀疏预分配，不是物理 `fallocate`。

**Roadmap**

- 断点续传与可恢复的 `.part` 元数据。
- TLS/加密与身份认证；评估 QUIC（加密、多路复用）替代 TCP。
- HDD 友好的顺序写/单 writer 模式，以及可配置的 chunk/缓冲。
- Windows 回退路径缓冲与 `FILE_FLAG_SEQUENTIAL_SCAN` 调优。
- GUI 瞬时速度窗口（最近 2–5 秒）和更完整的阶段诊断。
- 链路诊断模式：自动记录每阶段耗时、socket 统计和建议流数。

## 贡献与反馈

- 提交 issue 前先跑 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。
- 性能问题请附：操作系统/版本、Wi-Fi 还是有线、源/目标磁盘类型、文件大小、`--streams`、GUI 所处阶段、CLI 的纯传输/总耗时；能提供 `iperf3` 和本机复制结果更好。
- 失败/异常问题请附发送端和接收端双方的完整错误、阶段/百分比、磁盘空间和 `.part` 状态；收集清单见 [`docs/diagnostics.md`](docs/diagnostics.md)。
- 代码变更请保持 CLI 行为和协议兼容，并补充/更新测试；GUI 变更请附截图或 headless 互通结果。
- 仓库 Issues：<https://github.com/cosmos-voyage/ferry/issues>

## 变更记录

版本历史与主要变更见 [CHANGELOG.md](CHANGELOG.md)。

## License

代码以 MIT 许可发布，见 [`LICENSE`](LICENSE)（与 [`LICENSE-MIT`](LICENSE-MIT) 内容相同）。GUI 内嵌的 Noto Sans CJK SC 字体按 SIL Open Font License 1.1 授权，全文见 [`LICENSE-NOTO-CJK.txt`](LICENSE-NOTO-CJK.txt)。
