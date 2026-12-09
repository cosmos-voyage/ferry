# 如何提供有效日志

ferry 的发送端和接收端各自只能看到自己一侧的错误；接收端多流并发，一条流出错会让其他流一起中止，界面上的错误有时只是“二次错误”。只发一张 GUI 截图通常不足以定位问题。下面是一份最小但有效的收集流程。

## 1. 先用 CLI 复现

GUI 与 CLI 共用同一套传输内核。请尽量用相同文件、相同目录、相同 `--streams` 和相同覆盖设置，在 CLI 下复现一次；CLI 会把完整错误链打印到 stderr。

接收端（先启动）：

```powershell
# Windows PowerShell
.\ferry.exe recv --listen 0.0.0.0:9000 --out C:\test\incoming --force 2>&1 | Tee-Object -FilePath recv.log
"recv exit=$LASTEXITCODE"
```

```bash
# Linux / macOS
./target/release/ferry recv --listen 0.0.0.0:9000 --out /data/test/incoming --force 2>&1 | tee recv.log
echo "recv exit=${PIPESTATUS[0]}"
```

发送端：

```powershell
.\ferry.exe send C:\test\same-file.bin --connect <receiver-ip>:9000 --streams 4 2>&1 | Tee-Object -FilePath send.log
"send exit=$LASTEXITCODE"
```

```bash
./target/release/ferry send /data/test/same-file.bin --connect <receiver-ip>:9000 --streams 4 2>&1 | tee send.log
echo "send exit=${PIPESTATUS[0]}"
```

注意：

- `--force` 会替换目标文件并覆盖残留 `.part`。请先在测试目录或副本上复现，避免覆盖唯一副本。
- 如果是 panic，设置 `RUST_BACKTRACE=1` 后重跑。
- 两端都要保留日志；只保留接收端会丢掉发送端的连接/写入错误，反之亦然。

## 2. 记录环境与现场

至少提供：

- `ferry --version` 或 `ferry-gui --version`，以及操作系统版本。
- 文件大小、`--streams`、目标是否已存在、是否开启覆盖。
- GUI 失败/观察时的**阶段**（Hashing/Connecting/Transferring/Verifying/Finalizing）和百分比；不要只写“很慢”或“失败了”。
- 接收目录所在磁盘的剩余空间、文件系统类型（NTFS/APFS/ext4/网络盘）。
- `.part` 是否保留、大小多少；目标文件是否仍在、大小和属性。
- 发送端和接收端各自的完整错误文本（包括“Caused by”后面的每一层）。

Windows 常用命令：

```powershell
winver
fsutil volume diskfree C:
Get-PhysicalDisk | Format-Table FriendlyName,MediaType,Size,HealthStatus
attrib C:\test\incoming\same-file.bin
Get-ChildItem C:\test\incoming | Format-Table Name,Length,LastWriteTime
netsh wlan show interfaces
```

Linux/macOS：

```bash
uname -a
df -h /data/test/incoming
ls -l /data/test/incoming
```

Wi-Fi 场景额外记录：无线电类型（2.4/5/6 GHz）、信道、接收/发送速率、信号质量、是否使用 VPN/代理、是否 USB 网卡。协商速率不等于实际吞吐，最好附 `iperf3` 结果。

## 3. 做最小对照实验

一次只改一个变量，并记录每次的 CLI `平均吞吐` 与 `总耗时（含校验）`：

1. `--streams 1` 与 `--streams 4` 对比。
2. 覆盖已有目标 vs 发送到新文件名。
3. 大文件 vs 100 MB 左右的小文件。
4. 本机 loopback（`127.0.0.1`）vs 跨机。
5. 同一文件本地复制，得到磁盘基线。
6. `iperf3 -c <peer> -t 30`（单流）和 `-P 4`（四流）。

这些结果能区分“Wi-Fi/链路”“磁盘/杀毒软件”“覆盖路径”“多流实现”四类原因。

## 4. 提交 issue 时附什么

推荐按下面清单贴：

- [ ] 发送端日志（`send.log`）和接收端日志（`recv.log`），含退出码。
- [ ] `ferry`/`ferry-gui` 版本、两端操作系统。
- [ ] 文件大小、流数、目标是否已存在、是否开启覆盖。
- [ ] 失败时的阶段和百分比；GUI 截图（含“技术详情”全文）。
- [ ] 磁盘剩余空间、文件系统、`.part` 是否保留及其大小。
- [ ] 对照实验结果（streams 1/4、loopback、本地复制、iperf3）。
- [ ] Wi-Fi 信息（如适用）。

路径和文件名可能包含隐私信息，提交前可以替换成 `<dir>`、`<file>`，但请保留扩展名、大小、是否中文/空格等特征。

## 5. 常见误导

- **“流 #0 因其他流出错而中止”**：这是二次错误，真正失败的是另一条流；需要另一端的日志或其他流的错误才能定位。
- **GUI 的“速度”**：是当前阶段的累计平均，Hashing/Verifying 阶段也会显示；不等于瞬时网络吞吐。
- **总耗时**：包含发送前 SHA、接收后 SHA 和 ACK 等待；判断网络吞吐请看 CLI 的“平均吞吐”。
- **覆盖失败**：不一定是“允许覆盖”开关没传过去；也可能是磁盘空间、目标被占用、权限或传输中的连接重置。先按上面的对照实验缩小范围。
