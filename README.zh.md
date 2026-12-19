# MiniVCI-RS

[English](README.md) | 中文

用 Rust 重写的 XHorse **MINI-VCI** J2534 (v04.04) 驱动，支持跨平台编译、通过 **Tailscale** 远程使用设备，
并能把远程设备作为本地 J2534 设备提供给 Techstream、FORScan 等诊断软件。架构见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 组成

| 文件 | 说明 |
|---|---|
| `mvci_j2534_x86.dll` / `_x64.dll` / `_arm64.dll` | Windows J2534 驱动（Techstream 用 x86） |
| `libmvci_j2534.so` / `.dylib` | Linux / macOS 版同名 API 库 |
| `mvci-config` | 图形配置工具：选择 USB / 远程 / 转发模式、启动共享服务、注册驱动、开日志 |
| `mvci-server` | 命令行共享服务（树莓派等无界面机器） |

## 快速上手

### 1. 本机直接用 USB MiniVCI（Windows）
1. 安装 FTDI VCP 驱动，设备管理器里能看到 MiniVCI 的 COM 口。
2. 解压 `MiniVCI-RS-windows-x64.zip`，右键 `install.cmd` 以管理员运行（复制到 `C:\Program Files\MiniVCI-RS` 并注册 32/64 位驱动）。
3. 配置工具里“连接方式”选 **MiniVCI 本地 USB**，串口选“自动识别”或指定 COM 口，点 **测试设备**。
4. 打开 Techstream，接口选择 **MiniVCI-RS J2534**。

### 2. 远程使用（Tailscale）
两台机器都装好 Tailscale 并登录同一 tailnet。

**插着 MiniVCI 的机器（服务端）**
- 图形界面：配置工具 → 服务端 → 设备选“MiniVCI 本地 USB”→ 随机生成令牌 → 启动服务；或
- 命令行：`mvci-server --device usb --bind tailscale --token <令牌>`
- 树莓派开机自启：见 `packaging/linux/mvci-server.service`

**跑诊断软件的机器（客户端）**
1. 配置工具 → 客户端 → 连接方式选 **远程 TCP/IP (Tailscale)**。
2. 点“列出 Tailscale 设备”选中服务端，或手填 `100.x.y.z` / MagicDNS 名称，端口 30534，填入令牌。
3. 点 **测试设备**，能读到固件版本和电瓶电压即可。
4. Techstream / FORScan 里照常选 **MiniVCI-RS J2534**。

### 3. 其他模式
- **转发第三方 J2534 DLL**：把调用转给其它厂商驱动并记录全部报文（相当于 j2534-logger），或在服务端把任何 J2534 设备共享到网络。
- **回环测试 / 协议模拟器**：没有硬件时验证软件能否加载驱动、整条链路是否通。
- **蓝牙 ELM327 / vLinker MC+**：已预留配置项和接口，后端尚未实现。

## 配置文件

所有组件共用一个 TOML 文件（配置工具写，DLL 每次 `PassThruOpen` 时读）：

- Windows: `C:\ProgramData\MiniVCI-RS\config.toml`
- macOS: `~/Library/Application Support/MiniVCI-RS/config.toml`
- Linux: `~/.config/minivci-rs/config.toml` 或 `/etc/minivci-rs/config.toml`
- 环境变量 `MVCI_J2534_CONFIG` 可覆盖

```toml
mode = "remote"            # usb | remote | dll | elm327 | loopback | mvci-sim

[usb.link]
kind = "serial"
port = "auto"              # 或 "COM5" / "/dev/ttyUSB0"
baud = 115200

[remote]
host = "100.101.102.103"
port = 30534
token = "..."

[log]
enabled = true
level = "info"             # trace 会记录 MiniVCI 原始数据包
```

## 编译

```bash
cargo test --workspace                       # 单元测试 + 通过 C ABI 加载 DLL 的集成测试
scripts/build-all.sh                         # Linux 主机: Windows x86/x64 (mingw) + Linux x86/x64/arm64/armv7
scripts/build-windows.ps1                    # Windows 主机: MSVC x86/x64/arm64
scripts/build-macos.sh                       # macOS: arm64 + x86_64 通用二进制
```
`Jenkinsfile` 在 Jenkins 上构建并测试全部平台（Linux Docker 节点、Windows 节点、可选 macOS 节点），说明见 [docs/JENKINS.md](docs/JENKINS.md)。

32 位 Windows 的 stdcall 导出名已去修饰（MSVC 用 `.def`，MinGW 用 `--kill-at`），与 C 版 `mvci32.dll` 导出一致。

## 状态

- [x] MINI-VCI 协议全部命令（连接/读写/过滤器/周期报文/IOCTL/编程电压/版本）
- [x] J2534 DLL 14 个函数，线程安全，调用日志
- [x] TCP 远程 + Tailscale 地址发现 + 白名单 + 令牌
- [x] 配置工具、驱动注册（注册表 / Linux manifest）
- [ ] 真机验证（需要 MiniVCI 硬件 + Techstream 实测）
- [ ] 蓝牙 ELM327 / vLinker MC+ 后端
- [ ] 串口透传模式（远程 vLinker 给本地 FORScan 的 ELM 模式用）

## 致谢

- [falcon35180/MVCI-J2534](https://github.com/falcon35180/MVCI-J2534)：MINI-VCI 协议逆向和 C 版驱动，本项目的协议实现以此为基础。
- [MCU-Innovations/opta-j2534-rs](https://github.com/MCU-Innovations/opta-j2534-rs)：Rust J2534 驱动框架，参考了分层结构、32 位导出处理和 Linux 设备清单约定。
- [joeyoravec/j2534-logger](https://github.com/joeyoravec/j2534-logger)：J2534 调用日志思路。
- [NOELV70/j2534-tcp](https://github.com/NOELV70/j2534-tcp)：J2534 走 TCP 的思路。
- [tarequeh/DES](https://github.com/tarequeh/DES)：C 版使用的 DES 实现（本项目改用 RustCrypto `des`，并验证结果一致）。
