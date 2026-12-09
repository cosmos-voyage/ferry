# 性能排查记录：Wi-Fi 下 3.3 MB/s（2026-12）

- 日期：2026-12-09
- 状态：调查中。已完成只读代码审查和本机对照实验设计，尚缺现场 `iperf3`、单流和磁盘数据。
- 场景：Windows ↔ Windows、Wi-Fi、SSD、2.95 GB 文件；GUI 显示 8.5% 时约 3.3 MB/s。
- 关联 issue：性能跟踪 [#1](https://github.com/cosmos-voyage/ferry/issues/1)；覆盖失败 [#2](https://github.com/cosmos-voyage/ferry/issues/2)。

## 摘要

| 项目 | 记录 |
| --- | --- |
| 文件大小 | 2.95 GB |
| 观察点 | 进度 8.5% 时约 3.3 MB/s |
| 折算带宽 | 约 26–28 Mbps（按 MB=10^6 或 MiB 计算） |
| 若全程保持 | 约 15 分钟 |
| 初步结论 | 未发现 ferry 协议/CPU/ACK/GUI 能解释 26 Mbps 的单点瓶颈；优先怀疑 Wi-Fi 链路、测量阶段或磁盘/杀毒软件 |
| 重要前提 | 该数字必须来自 **Transferring** 阶段。GUI 在 Hashing/Verifying 阶段也显示“速度”，那两个阶段与网络无关 |

## 现象与测量口径

1. GUI 的速度是**累计平均**：`done / elapsed`，不是最近几秒的瞬时速度（`gui/src/app.rs:1189`、`src/stats.rs:17-24`）。启动阶段、首个 chunk、Wi-Fi 速率协商会把早期平均值压低，但通常只影响前几秒。
2. 8.5% × 2.95 GB ≈ 251 MB；若此时仍是 3.3 MB/s，说明已经过去约 76 秒。TCP 慢启动和 Wi-Fi 速率自适应一般不会持续这么久，因此“只是还没跑起来”解释力有限。
3. 如果 3.3 MB/s 是用“总耗时（含发送前哈希、接收后校验、ACK 等待）”反推的，实际传输段可能不同。应分开看 CLI 摘要中的 `平均吞吐`（纯传输）和 `总耗时（含校验）`。
4. 如果 8.5% 出现在 Hashing 或 Verifying，3.3 MB/s 是磁盘/杀毒软件的读写速度，不是 Wi-Fi 吞吐；此时应优先查磁盘、实时扫描、网络盘/加密盘。

## 已核对的事实（只读代码审查）

- **协议开销可忽略**：每 4 MiB chunk 的额外开销是 12 字节帧头 + 8 字节 offset，共 20 字节，约占 0.0005%；2.95 GB 约 703 个 chunk，3.3 MB/s 下约 0.8 chunk/s（`src/protocol.rs:12-13`、`src/transfer/sender.rs:20`）。
- **Windows 回退路径的系统调用量很低**：发送端非 Linux 平台使用 256 KiB 缓冲（`src/zerocopy.rs:7,86-109`），4 MiB chunk 约需 16 次读 + 16 次写；3.3 MB/s 下约 25 次系统调用/秒，CPU 拷贝不是 26 Mbps 的瓶颈。
- **socket 缓冲充足**：发送/接收都设置 `TCP_NODELAY` 和 4 MiB 的 socket 缓冲（`src/transfer/sender.rs:132-137`、`src/transfer/receiver.rs:355-360`）。26 Mbps、20 ms RTT 的 BDP 约 65 KB，远小于 4 MiB。
- **接收端写入不是单点**：`.part` 用 `set_len` 预分配（Linux 为稀疏文件），每条连接独立线程按 offset `pwrite`；Windows 走 `seek_write`（`src/transfer/receiver.rs:138-146,505`、`src/zerocopy.rs:132-150`）。SSD 上 4 MiB 粒度的乱序写通常不会把吞吐压到 26 Mbps。
- **GUI 不阻塞传输**：进度通过无界 `mpsc` 发送（`gui/src/job.rs:55-67`），每帧只取一个事件（`gui/src/app.rs:278-362`）；3.3 MB/s 下约 1 个事件/秒，不会形成背压。高速时可能出现进度显示滞后，但不影响传输本身。
- **SHA-256 不是瓶颈**：发送前、接收后各一次全量读，1 MiB 缓冲、单线程（`src/checksum.rs:8,16`）；常见 CPU 上软件 SHA-256 为数百 MB/s，3.3 MB/s 只占很小一部分 CPU。杀毒软件拦截读文件时例外。
- **ACK 只在最后**：接收端完成 SHA 校验并 `rename` 后才回 ACK（`src/transfer/receiver.rs:329-331`），不参与传输节流；发送端最多等 120 秒（`src/transfer/sender.rs:23,239`），等待会计入总耗时，但不影响纯传输吞吐。
- **loopback 参考**：本机 localhost、page cache 预热时曾达到约 2 GB/s 量级。这不是网卡性能，但说明协议、chunk 和 work-stealing 本身没有 26 Mbps 的硬上限。

## 仍需验证的假设（按优先级）

1. **Wi-Fi 链路/AP**：2.4 GHz 拥塞、20 MHz 频宽、信号弱、重传、省电模式、band steering、USB 网卡、VPN/代理，都会让“协商速率 300 Mbps”显示得很好但实际只有几十 Mbps。
2. **测量阶段**：8.5% 时 GUI 处于哪个阶段？如果是 Hashing/Verifying，问题在磁盘或实时扫描，不在 Wi-Fi。
3. **磁盘/杀毒软件**：Defender 对 `.part` 的每次写入和 SHA 的整文件读取做实时扫描；SSD 剩余空间不足、外置硬盘盒、SMR/QLC 降速也可能放大耗时。
4. **长传输中的连接重置**：2.95 GB 在 3.3 MB/s 下要传约 15 分钟，Wi-Fi 漫游、AP 掉线或网卡省电可能重置其中一条流；接收端会让所有流中止，当前错误信息还可能隐藏真正的根因（见覆盖失败 issue [#2](https://github.com/cosmos-voyage/ferry/issues/2)）。
5. **多流在 Wi-Fi 上的空口竞争**：4 条 TCP 流不一定比 1 条快；先测 `--streams 1`，再测 4/8。
6. **Windows TCP/驱动因素**：自动调优、offload、网卡驱动、节能设置；可用另一台机器/网卡/有线对比。

## 验证步骤

建议按顺序做，避免一次改多个变量：

```powershell
# 1. 看 Wi-Fi 真实状态：无线电类型、信道、接收/发送速率、信号质量
netsh wlan show interfaces

# 2. 纯链路：接收端 iperf3 -s；发送端先单流，再 4 流
iperf3 -c <peer> -t 30
iperf3 -c <peer> -t 30 -P 4

# 3. ferry 单流 vs 多流（同一文件、同一目录、同一覆盖设置）
.\ferry.exe recv --listen 0.0.0.0:9000 --out C:\test --force
.\ferry.exe send C:\test\same-file.bin --connect <peer>:9000 --streams 1
.\ferry.exe send C:\test\same-file.bin --connect <peer>:9000 --streams 4

# 4. 本机 loopback，区分“协议/磁盘”与“网络”
.\ferry.exe recv --listen 127.0.0.1:9001 --out C:\test\loop --force
.\ferry.exe send C:\test\same-file.bin --connect 127.0.0.1:9001 --streams 4

# 5. 同文件本地复制，得到磁盘基线
Copy-Item C:\test\same-file.bin C:\test\copy.bin
```

补充：

- 用 5 GHz/6 GHz 或有线千兆重复第 2、3 步；若有线正常，基本可锁定 Wi-Fi。
- 临时把测试目录加入 Defender 排除项，再跑一次 SHA/传输，观察是否显著变化；测试后恢复。
- 资源监视器同时看磁盘队列、网络和 CPU，确认瓶颈不在磁盘或单核。
- 记录每次的 CLI `平均吞吐` 和 `总耗时（含校验）`，不要只用 GUI 8.5% 的累计值。

## 待办优化项

- **P0 诊断**：GUI 增加最近 2–5 秒的滚动速度、分阶段耗时（哈希/传输/校验/收尾）和可复制的诊断摘要；CLI 增加结构化日志/统计输出。
- **P0 错误归因**：发送/接收线程收集所有流的错误，优先报告真正的首个失败，而不是“因其他流出错而中止”；详见覆盖失败 issue [#2](https://github.com/cosmos-voyage/ferry/issues/2)。
- **P1 覆盖路径**：预检目标盘剩余空间（覆盖时旧文件和新 `.part` 可能同时存在）；Windows 使用原子替换，避免先删目标再 rename。
- **P1 磁盘友好**：为 HDD/SMR 提供单 writer 顺序写选项；chunk 大小和回退缓冲可配置。
- **P2 平台优化**：Windows 评估 `TransmitFile` 等零拷贝路径；补充 socket 统计和自动流数建议。
- **P2 基准工具**：提供 `scripts/bench` 统一跑 loopback、streams 1/4/8、iperf3 对照，减少手工变量。

## 结论边界

本记录基于只读代码审查和一次 64 MiB 的 Windows 覆盖路径冒烟测试，没有现场抓包、`iperf3`、Wi-Fi 信号/速率、磁盘队列或 8.5% 时的阶段截图。因此“链路为主”是初判，不是已证结论；在拿到上述数据前，不应把 3.3 MB/s 归因于 ferry 的协议或 GUI。
