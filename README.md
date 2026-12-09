# ferry

`ferry` 是一个用 Rust 实现的多流 + 零拷贝大文件快传工具，面向**可信局域网**中的整文件传输。它用多条并行 TCP 连接分摊传输工作，Linux 上通过 `sendfile(2)` 把文件直接送进 socket，接收端多线程 `pwrite` 到预分配文件，最后用整文件 SHA-256 校验完整性。0.2.0 起提供同一套传输内核驱动的 CLI 和原生桌面 GUI（egui/eframe，无 WebView）。

> 传输内容为明文，没有加密和身份认证，请只在可信网络中使用。

## 特性

- 一个工作区、两个二进制：`ferry`（CLI，`send` / `recv` 子命令）与 `ferry-gui`（桌面 GUI），共用 `ferry` 库中的传输内核。
- 自定义二进制协议（magic + version + 定长帧头），HELLO 携带文件名、大小、SHA-256、流数量、chunk 大小；0.2 起接收端校验落盘后回 ACK，发送端可确认“接收端已校验”。
- 发送端 N 条 TCP 连接（默认 4，范围 1–32），全局原子计数器做 work-stealing，chunk 默认 4 MiB。
- Linux 上使用 `libc::sendfile` 零拷贝发送文件内容；非 Linux 或 sendfile 不可用时自动回退到 `read`/`write`。
- 接收端预分配 `<name>.part`，多线程按 offset `pwrite`；收齐并校验 SHA-256 通过后才重命名为最终文件。
- 进度条显示字节数与速度；结束时打印耗时和平均吞吐。
- 文件名只取 basename，拒绝路径穿越；目标已存在时默认拒绝覆盖，可用 `--force`。
- 空文件、中文/UTF-8 文件名均可正确处理。
- 设置 `TCP_NODELAY`，并把 socket 收发缓冲调大到 4 MiB（受系统上限约束）。
- GUI 支持拖放、文件/目录选择、主题与中英文即时切换、配置持久化、后台线程传输与取消。

## 构建

需要 Rust stable（本项目在 rustc 1.99.1 上验证）。工作区同时构建 CLI 和 GUI：

```bash
cargo build --release --workspace
./target/release/ferry --version
./target/release/ferry-gui --version
```

只构建其中一个时可用 `-p ferry` 或 `-p ferry-gui`。GUI 使用 eframe/egui 的 `glow`（OpenGL）后端，不依赖 WebView；Linux 需要可用的 X11/Wayland 显示服务与 OpenGL 驱动。

### Linux

```bash
cargo build --release --workspace
```

Linux 需要常规 C 工具链；`sendfile` 路径不需要额外依赖。GUI 在无 GPU 的环境可用 `LIBGL_ALWAYS_SOFTWARE=1` 走软件渲染。

### macOS

```bash
# 安装 Rust 后
cargo build --release --workspace
```

产物在 `target/release/ferry` 和 `target/release/ferry-gui`。macOS 上**没有 Linux 的 sendfile 零拷贝路径**，会走 `read`/`write` 回退：功能完整，但发送端多一次用户态拷贝，CPU 占用和峰值吞吐会受影响，多流仍然有效。

首次运行未签名二进制时，Gatekeeper 可能提示“无法验证开发者”。可以右键选择“打开”，或执行：

```bash
xattr -d com.apple.quarantine ./target/release/ferry ./target/release/ferry-gui
```

仓库内的 GitHub Actions 配置会构建 macOS x86_64 / aarch64 产物，但均为**未签名、未公证**版本；本项目当前环境未实际运行验证 macOS 产物。

### Windows

```powershell
cargo build --release --workspace
.\target\release\ferry.exe --version
.\target\release\ferry-gui.exe --version
```

Windows 直接运行两个 exe 即可，无需安装。Windows 上没有 `sendfile`，程序按设计走 `read`/`write` 回退路径，这是预期行为，不影响功能与 SHA-256 校验。

在 Linux 上交叉编译 Windows GNU 版（需要 `x86_64-w64-mingw32-gcc`）：

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --workspace --target x86_64-pc-windows-gnu
```

产物为 `target/x86_64-pc-windows-gnu/release/ferry.exe` 和 `ferry-gui.exe`。

## 使用

接收端（先启动）：

```bash
# 监听所有网卡的 9000 端口，文件落到 /data/incoming/
ferry recv --listen 0.0.0.0:9000 --out /data/incoming

# 端口 0：随机端口，启动日志会打印实际地址
ferry recv --listen 127.0.0.1:0 --out /tmp/inbox

# 覆盖已有同名文件（以及残留的 .part）
ferry recv --listen 0.0.0.0:9000 --out /data/incoming --force
```

发送端：

```bash
ferry send ./big.iso --connect 192.168.1.20:9000
ferry send ./big.iso --connect 192.168.1.20:9000 --streams 8
```

`--out` 的语义：

- 不存在或已存在的**目录**，或路径以 `/`（Windows 下也接受 `\`）结尾：视为目录，最终文件名为 HELLO 中的 basename。
- 其他非目录路径：视为目标文件路径，可直接改名。
- 不传 `--out`：写到当前目录。
- 缺失的父目录会自动创建。

示例：

```bash
# 接收为指定文件名
ferry recv --listen 127.0.0.1:0 --out /tmp/renamed.iso

# 发送端指定流数
ferry send /data/big.iso --connect 10.0.0.5:9000 --streams 16
```

### 参数

| 子命令 | 参数 | 说明 |
| --- | --- | --- |
| `send` | `<FILE>` | 要发送的普通文件 |
| `send` | `--connect <HOST:PORT>` | 接收端地址，必填 |
| `send` | `--streams <N>` | 并行 TCP 流数量，默认 4，范围 1–32 |
| `recv` | `--listen <ADDR:PORT>` | 监听地址，必填；端口 0 表示随机端口 |
| `recv` | `--out <PATH>` | 输出目录或文件路径，默认当前目录 |
| `recv` | `--force` | 允许覆盖已存在的目标文件和 `.part` |

## GUI

`ferry-gui` 是原生桌面界面（egui/eframe，OpenGL），传输逻辑直接调用 `ferry` 库，与 CLI 使用同一套协议和校验流程。

```bash
ferry-gui                 # 空白启动
ferry-gui ./big.iso       # 启动时预选文件
```

顶部栏提供“发送 / 接收”切换、太阳/月亮主题按钮和“中 / EN”语言按钮；主题、语言、上次地址、流数和接收目录都会立即保存，下次启动恢复。

### 发送

- 把文件拖到窗口任意位置，或点击拖放区通过系统文件选择器选择；显示文件名与大小。
- 目标地址默认 `:9000`（省略主机时按 `127.0.0.1` 处理），默认端口 9000。
- 并行流 1–32，默认 4。
- 开始后显示阶段、百分比、已传/总量、实时速度与剩余时间；可随时取消，取消会清理连接并保留接收端 `.part`。
- 完成后显示 SHA-256、耗时和平均速度；接收端为 0.2 及以上时显示“接收端 SHA-256 校验通过”徽章。对端为 0.1 时不回 ACK，界面显示“未确认”，但文件仍由接收端独立校验后才落盘。

### 接收

- 监听地址默认 `0.0.0.0:9000`；端口 0 表示随机端口，启动后显示实际端口。
- 接收目录可手动输入或用系统目录选择器；首次运行默认 `~/Downloads`。
- “本机可用地址”列出各网卡地址及端口，一键复制，便于发给发送端。
- “允许覆盖”默认关闭；同名目标或残留 `.part` 存在时拒绝接收并给出可读错误。
- 完成后显示文件路径、大小、耗时、平均速度和 SHA-256，可直接“打开所在文件夹”。

### 快捷键

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+1` / `Ctrl+2` | 切到发送 / 接收 |
| `Ctrl+O` | 选择文件（发送页） |
| `Ctrl+Enter` | 开始当前页的发送或监听 |
| `Ctrl+T` | 切换浅色 / 深色主题 |
| `Ctrl+L` | 切换中文 / English |

### 配置

使用 `dirs` 的平台配置目录，TOML 明文保存：

- Linux：`~/.config/ferry/config.toml`
- Windows：`%APPDATA%\ferry\config.toml`
- macOS：`~/Library/Application Support/ferry/config.toml`

字段为 `theme`（`light`/`dark`）、`language`（`zh`/`en`）、`send_addr`、`streams`、`recv_dir`。解析失败或数值越界会回退到安全默认值；保存时先写临时文件再原子重命名。

### 界面截图

均为 Xvfb 下真实运行的 `ferry-gui` 0.2.0 窗口截图，未做拼接或修饰。更多见 `docs/screenshots/`。

| 发送（浅色，中文） | 发送（深色，英文） |
| --- | --- |
| ![发送浅色中文](docs/screenshots/send-light-zh.png) | ![发送深色英文](docs/screenshots/send-dark-en.png) |

| 接收（浅色，中文） | 接收（深色，英文） |
| --- | --- |
| ![接收浅色中文](docs/screenshots/receive-light-zh.png) | ![接收深色英文](docs/screenshots/receive-dark-en.png) |

发送完成后的校验结果：

![发送完成深色英文](docs/screenshots/send-success-dark-en.png)

### GUI 构建

```bash
cargo build --release -p ferry-gui
./target/release/ferry-gui
```

CJK 字体为内嵌的 Noto Sans CJK SC（OFL-1.1，见 `LICENSE-NOTO-CJK.txt`），因此任意中文文件名都能显示；GUI 不读取系统字体作为回退。

## 原理

### 多流与 work-stealing

发送端先计算整文件 SHA-256，然后建立 N 条 TCP 连接，每条连接先发送相同的 HELLO（只有 `stream_index` 不同）。之后所有发送线程共享一个 `AtomicU64` 计数器：

```text
loop {
    i = next.fetch_add(1)
    if i >= chunk_count { send DONE; break }
    offset = i * chunk_size
    send CHUNK(offset, data)
}
```

每个线程按需领取下一个 chunk，快的流自然多干活，不需要静态分片，也不会出现某条流拖尾。接收端为每条连接开一个线程，读取 CHUNK 后按 offset 直接 `pwrite` 到预分配文件，因此写入顺序无关。

### sendfile 零拷贝

Linux 上每个 chunk 的发送顺序是：

1. 先写 CHUNK 帧头（12 字节帧头 + 8 字节 offset，共 20 字节）；
2. 对 chunk 数据调用 `sendfile(out_fd=socket, in_fd=file, offset, len)`，循环处理短写与 `EINTR`。

这样文件数据不经过发送进程的用户态缓冲区。若 sendfile 返回 `ENOSYS`/`EINVAL`/`EXDEV`/`EOPNOTSUPP`/`EPERM`，该连接会标记为“不支持”，后续 chunk 改走 `read` + `write`。其他 socket 错误（如 `EPIPE`、超时）直接报错，不会误降级。

macOS/Windows 全部使用回退路径。回退路径按 256 KiB 块读取文件并写入 socket；功能一致，只是多一次用户态内存拷贝。

### 接收、校验与原子落盘

1. HELLO 到达后校验文件名、流数量、chunk 大小，并检查所有连接的元数据一致。
2. 检查目标是否已存在；无 `--force` 直接拒绝（不创建 `.part`）。
3. 创建 `<name>.part` 并 `set_len(file_size)` 预分配（稀疏文件）。
4. 多线程 `pwrite`，同时用 chunk 标记数组防止重复，并校验 offset 对齐、chunk 长度、文件边界。
5. 所有流发送 DONE 后，检查已接收字节数等于文件大小、所有 chunk 均已覆盖。
6. 重新流式计算 `.part` 的 SHA-256，与 HELLO 中的值比较。
7. 只有校验通过才 `rename` 为最终文件；失败或中断则保留 `.part` 并返回非零退出码。

接收端对每条连接设置 120 秒读超时，accept 阶段有 15 秒握手超时，避免对端异常时永久挂起。

## 协议

所有整数为网络字节序（大端）。帧头固定 12 字节：

| 字段 | 长度 | 说明 |
| --- | --- | --- |
| magic | 4 | ASCII `FRRY` |
| version | 2 | 当前为 1 |
| type | 1 | 1=HELLO，2=CHUNK，3=DONE，4=ACK |
| flags | 1 | 保留，当前为 0 |
| payload_len | 4 | 负载长度（u32） |

HELLO 负载（固定 50 字节 + 文件名）：

| 字段 | 长度 | 说明 |
| --- | --- | --- |
| name_len | 2 | 文件名字节数，≤ 4096 |
| file_size | 8 | 文件总字节数 |
| sha256 | 32 | 整文件 SHA-256 |
| stream_total | 2 | 流总数，1–32 |
| stream_index | 2 | 当前流索引，0-based |
| chunk_size | 4 | chunk 大小，当前发送端固定 4 MiB |
| name | name_len | UTF-8 basename |

CHUNK 负载为 `offset: u64` + 数据；`payload_len = 8 + 数据长度`。
DONE 无负载，表示该流结束。ACK 无负载，只在第一条连接上发送。

安全校验：

- 文件名必须是纯 basename：拒绝空名、`.`、`..`、`/`、`\`、NUL，长度上限 4096 字节。
- 每条连接的 HELLO 元数据必须完全一致，`stream_index` 必须唯一且在范围内。
- chunk offset 必须按 chunk 大小对齐，长度必须等于 `min(chunk_size, file_size - offset)`，且不能重复。

0.2 起，接收端在所有 chunk 收齐、SHA-256 校验通过并 `rename` 落盘后，会在第一条连接上回一帧 ACK。发送端等待 ACK 最多 120 秒，收到后 `receiver_verified = true`；对端为 0.1 时会直接关闭连接，发送端读取到 EOF 后按“未确认”处理，不会报错，协议保持向后兼容。ACK 只表示接收端已完成校验和落盘，不改变数据面流程。

## 与 rsync / scp 的差异

| 维度 | ferry | rsync | scp |
| --- | --- | --- | --- |
| 传输方式 | 多 TCP 流并行 + work-stealing | 单流为主，可压缩 | 单流（现代 OpenSSH 内部用 SFTP） |
| 增量能力 | 无，整文件传输 | 有 delta 算法，可续传式增量 | 无 |
| 完整性 | 发送前/接收后整文件 SHA-256 | 默认滚动校验，可选整文件校验 | 依赖 SSH/传输层 |
| 零拷贝 | Linux sendfile | 否 | 否 |
| 加密/认证 | 无，明文 | 可走 SSH | SSH |
| 断点续传 | 无（失败保留 `.part`） | 有 | 部分场景支持 |
| 适用场景 | 可信局域网内的大文件整文件快传 | 增量同步、备份 | 临时安全拷贝 |

ferry 的定位不是替代 rsync：它牺牲增量、加密和断点续传，换取实现简单、多流聚合带宽和 Linux 零拷贝发送。

## 性能说明

- 默认 chunk 为 4 MiB，进度统计中的 MB/GB 按 1024² 计算。
- loopback 测试受 page cache、CPU、文件系统和 SHA-256 计算影响，**不能代表真实网卡性能**；真实网络下多流通常用于填满高带宽时延积链路。
- 发送前计算 SHA-256、接收后重新校验都会消耗额外时间和 CPU，但它们不计入传输吞吐统计。
- 流数量不是越多越好：超过链路或磁盘并发能力后可能因锁竞争/上下文切换而下降，建议从 4 开始试。

## 开发与测试

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/e2e.sh
./scripts/gui-e2e.sh
```

单元测试覆盖帧头/HELLO/ACK 编解码、截断与超长负载、非法 magic/version/type、文件名穿越、流索引与 chunk 大小边界、chunk offset 编码，以及 GUI 的配置序列化/越界回退和中英文表结构一致性。

CLI 端到端脚本会生成 256 MiB 随机文件，分别用 1/4/8 条流传输并比对 SHA-256，同时覆盖空文件、中文文件名、`--out` 指定文件、`--force` 保护/覆盖、`--streams 33` 拒绝以及发送端中断时接收端不挂死。

`scripts/gui-e2e.sh` 生成 64 MiB 中文名文件，用 `ferry-gui --headless-send` / `--headless-recv` 做三种真实本机互通：GUI→CLI、CLI→GUI、GUI→GUI，并检查 SHA-256 与接收端确认。headless 模式复用 GUI 的后台任务和传输库，只把进度打印到 stdout，便于无显示环境自动化；正常 GUI 模式不受影响。

完整测试记录、环境与已知限制见 [TEST-REPORT.md](TEST-REPORT.md)。

## 限制与后续

- **明文传输，无加密、无认证**：CLI 和 GUI 都一样，仅建议在可信局域网使用；不要直接暴露到公网。
- 无断点续传；失败保留 `.part`，需要人工清理或用 `--force` / “允许覆盖”重试。
- ACK 只用于告知发送端“接收端已完成校验并落盘”，不是身份认证，也不能防止中间人篡改。
- 一个接收端进程服务一次传输；不支持多发送端并发聚合。
- 不保留权限、属主、mtime、符号链接等元数据，只传文件内容。
- GUI 的 Windows 产物未做代码签名，首次运行可能触发 SmartScreen“更多信息 → 仍要运行”；macOS 产物未签名/未公证，需要右键“打开”或执行 `xattr -d com.apple.quarantine`。
- Linux GUI 需要 X11/Wayland 显示服务和 OpenGL 驱动；纯服务器环境可用 Xvfb + `LIBGL_ALWAYS_SOFTWARE=1`，但不属于常规使用场景。
- 未实现 QUIC / RDMA；后续可将传输层替换为 QUIC（加密、多路复用）或 RDMA（更高吞吐、更低 CPU）。
- Windows/macOS 走用户态回退路径，性能预期低于 Linux sendfile。

## License

代码以 MIT 许可发布，见 `LICENSE`（与 `LICENSE-MIT` 内容相同）。GUI 内嵌的 Noto Sans CJK SC 字体按 SIL Open Font License 1.1 授权，全文见 `LICENSE-NOTO-CJK.txt`。
