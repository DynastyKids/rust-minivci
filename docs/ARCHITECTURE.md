# MiniVCI-RS 架构说明

## 目标

1. 用 Rust 重写 XHorse MINI-VCI 的 J2534 v04.04 驱动（参考 `falcon35180/MVCI-J2534`）。
2. 一套代码编译到 Windows (x86 / x64 / ARM64)、macOS (Intel / Apple Silicon)、Linux (x86 / x64 / ARM64 / ARMv7)。
3. 通过 TCP/IP（推荐 Tailscale）远程使用设备。
4. 本地中间层驱动 + 配置界面：远程设备在本机表现为普通 J2534 设备，Techstream / FORScan 等直接选用。
5. 预留 vLinker MC+ 等蓝牙 ELM327/STN 设备的接入位置。

## 分层

```
 诊断软件 (Techstream 32 位 / FORScan / ODIS / Xentry …)
        │  LoadLibrary + PassThru* (stdcall, 注册表 PassThruSupport.04.04)
        ▼
 ┌──────────────────────────────┐
 │ mvci-j2534  (cdylib)         │  14 个导出函数, C 结构 <-> Rust 类型, 线程安全,
 │ mvci_j2534_x86.dll / .so ... │  ReadMsgs 超时切片, panic 不越过 FFI
 └──────────────┬───────────────┘
                │ trait PassThru (j2534-api)
                │ 打开设备时按配置文件选择后端, 外面统一包一层 Traced (调用日志)
   ┌────────────┼─────────────┬───────────────┬──────────────┬─────────────┐
   ▼            ▼             ▼               ▼              ▼             ▼
 Mvci        Remote        DllBackend      Elm327 (预留)   Loopback     Mvci + sim
 (mvci-      (j2534-net    (转发第三方     vLinker MC+     回环测试     协议模拟器
  driver)     TCP 客户端)   J2534 DLL)
   │            │
   │ trait Link (vci-link)        ┌─────────────────────────────┐
   ├─ SerialLink: USB FTDI / 蓝牙 SPP 虚拟串口                   │
   ├─ TcpLink:    Wi-Fi OBD / ser2net                           │
   └─ BLE:        预留 (feature "ble")                          │
                │ TCP (u32 长度 + bincode 帧)                     │
                ▼                                               │
        mvci-server  ── 远端机器 (树莓派/笔记本, 插着 MiniVCI) ───┘
           └ 把任意本地后端 (usb / dll / loopback / sim) 共享出去
```

| crate | 作用 |
|---|---|
| `crates/j2534-api` | J2534 常量、C 结构、`PassThru` trait、`Traced` 日志包装 (对应 j2534-logger)、`DllBackend` (加载其他厂商 DLL)、`Loopback` |
| `crates/vci-link` | 物理链路抽象 `Link`：串口 (USB/蓝牙SPP)、原始 TCP、BLE 预留、内存管道 |
| `crates/mvci-driver` | MINI-VCI 协议：分帧、XOR 校验、DES-ECB 会话加密、全部命令；附带固件侧模拟器 |
| `crates/j2534-net` | 远程协议、`Remote` 客户端后端、服务端、CIDR 白名单、Tailscale 地址/节点发现 |
| `crates/vci-host` | 配置文件、后端工厂、文件日志、注册表/Linux manifest 注册 |
| `crates/mvci-j2534` | 最终的 J2534 DLL / .so / .dylib |
| `apps/mvci-server` | 命令行服务端 (适合树莓派 + systemd) |
| `apps/mvci-config` | 图形配置工具：客户端 / 服务端 / 驱动注册 / 日志 |

## MINI-VCI 协议 (来自 mvci32.c)

* 串口 115200 8N1，无流控；打开后 RTS 拉低、DTR 脉冲、等 400 ms，发送 `03 00 03` 唤醒包。
* 包格式：`[总长 LE16][数据长 LE16][数据][补零][XOR]`，从“数据长”开始到补零部分做 DES-ECB 加密（补齐 8 字节）。
* 握手：明文发送 `01 "MVCI-T"`，设备回 `01 + 8 字节 DES 密钥`，之后双向加密。
* 命令码：03 读版本、07 连接、08 断开、09 读报文、0A 写报文、0B/0C 过滤器、0D 编程电压、0E IOCTL、0F/10 周期报文。
* 已对照 C 源码里的 DES 实现与标准 DES 测试向量验证一致。

相对 C 版修正的问题：GET/SET_CONFIG 列表下标错误、过滤器长度取值错误、FIVE_BAUD/FAST_INIT 结果写到 pInput、ADD/DELETE_FUNCT_MSG_LOOKUP_TABLE 成功也返回错误、ReadMsgs 不支持超时、ID 用 GetTickCount 可能重复、全局状态无锁。

## 远程访问 (Tailscale)

* 传输层本身不加密，依赖 Tailscale (WireGuard) 加密；服务端默认只监听本机 Tailscale 地址，且只接受 `100.64.0.0/10`、`fd7a:115c:a1e0::/48` 和本机回环的连接，另可设置访问令牌。
* 一次只允许一个客户端打开设备，客户端断线时服务端自动关闭设备。
* `ReadMsgs` 的超时由服务端执行，避免每次轮询都走一次网络往返。

## “变成本地设备”是怎么实现的

J2534 软件不扫描 USB，而是读注册表 `HKLM\SOFTWARE\PassThruSupport.04.04\*` 里的 `FunctionLibrary` 加载 DLL。
所以只要把 `mvci_j2534_x86.dll` 注册进去，远程设备就在 Techstream / FORScan 的设备列表里显示为“MiniVCI-RS J2534”，不需要虚拟 USB 内核驱动。
注意 Techstream 是 32 位程序，读的是 `WOW6432Node` 视图，必须注册 32 位 DLL（配置工具会同时注册 32/64 位）。

## 蓝牙 vLinker MC+ 预留方案

vLinker MC+ 走的是 ELM327/STN AT 指令集，不是 MiniVCI 协议，因此接入点是一个新的设备后端：

1. 链路：经典蓝牙配对后系统生成串口 (Windows COMx / Linux rfcomm / macOS /dev/cu.*)，直接用现有 `SerialLink`；BLE 版本实现 `vci-link` 的 `ble` feature (btleplug)。
2. 后端：新建 `crates/elm-driver`，实现 `PassThru`：`connect` → `ATZ/ATE0/ATSP6/ATCAF0`，`write_msgs` → 设置头 `ATSH` + 发送十六进制，`read_msgs` 解析回包；ISO15765 可用 STN 的 `STPX` 或软件 ISO-TP。
3. 配置里 `mode = "elm327"` 和界面选项已经预留，目前返回 `ERR_NOT_SUPPORTED`。
4. 由于所有后端共用同一个 `PassThru` trait，ELM 后端写好后自动获得：本地 J2534 DLL、TCP 远程共享、日志。

另一种用法：FORScan 本身支持 ELM327 串口。如果要把远程的 vLinker 给本地 FORScan 用 ELM 模式，可以加一个“串口透传”模式（服务端把串口原始字节转发到 TCP，本地用 com0com / socat 生成虚拟 COM 口），列在后续计划。
