# MiniVCI-RS

English | [中文](README.zh.md)

A Rust rewrite of the J2534 (v04.04) pass-thru driver for the XHorse **MINI-VCI**. It builds for every major platform,
lets you use the device remotely over **Tailscale**, and presents a remote device to diagnostic software such as
Techstream and FORScan as an ordinary local J2534 interface. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (Chinese) for the design.

## Components

| File | Purpose |
|---|---|
| `mvci_j2534_x86.dll` / `_x64.dll` / `_arm64.dll` | Windows J2534 driver (Techstream needs the x86 one) |
| `libmvci_j2534.so` / `.dylib` | The same API for Linux / macOS |
| `mvci-config` | GUI: choose USB / remote / forwarding mode, run the sharing server, register the driver, enable logging |
| `mvci-server` | Command-line sharing server (headless boxes such as a Raspberry Pi) |

## Quick start

### 1. Local USB MiniVCI (Windows)
1. Install the FTDI VCP driver so the MiniVCI shows up as a COM port in Device Manager.
2. Unzip `MiniVCI-RS-windows-x64.zip` and run `install.cmd` as Administrator (copies to `C:\Program Files\MiniVCI-RS` and registers the 32- and 64-bit drivers).
3. In the config tool choose **MiniVCI 本地 USB** (local USB), pick "auto-detect" or a COM port, and click **测试设备** (test device).
4. Start Techstream and select the **MiniVCI-RS J2534** interface.

### 2. Remote use (Tailscale)
Install Tailscale on both machines and sign in to the same tailnet.

**Machine with the MiniVCI plugged in (server)**
- GUI: config tool → Server tab → device "MiniVCI 本地 USB" → generate a token → start; or
- CLI: `mvci-server --device usb --bind tailscale --token <token>`
- Start on boot on a Raspberry Pi: see `packaging/linux/mvci-server.service`

**Machine running the diagnostic software (client)**
1. Config tool → Client tab → mode **远程 TCP/IP (Tailscale)** (remote).
2. Click "list Tailscale devices" and pick the server, or type its `100.x.y.z` address / MagicDNS name; port 30534; enter the token.
3. Click **test device**: you should see the firmware version and battery voltage.
4. Select **MiniVCI-RS J2534** in Techstream / FORScan as usual.

### 3. Other modes
- **Forward to another J2534 DLL**: pass every call to another vendor's driver while logging all traffic (like j2534-logger), or share any J2534 device over the network from the server.
- **Loopback / protocol simulator**: check that software loads the driver and the whole chain works, without hardware.
- **Bluetooth ELM327 / vLinker MC+**: config option and interface are reserved; the backend is not implemented yet.

## Configuration

All components share one TOML file (written by the config tool, read by the DLL on every `PassThruOpen`):

- Windows: `C:\ProgramData\MiniVCI-RS\config.toml`
- macOS: `~/Library/Application Support/MiniVCI-RS/config.toml`
- Linux: `~/.config/minivci-rs/config.toml` or `/etc/minivci-rs/config.toml`
- Override with the `MVCI_J2534_CONFIG` environment variable

```toml
mode = "remote"            # usb | remote | dll | elm327 | loopback | mvci-sim

[usb.link]
kind = "serial"
port = "auto"              # or "COM5" / "/dev/ttyUSB0"
baud = 115200

[remote]
host = "100.101.102.103"
port = 30534
token = "..."

[log]
enabled = true
level = "info"             # trace also records raw MINI-VCI packets
```

## Building

```bash
cargo test --workspace                       # unit tests + integration test that loads the DLL through its C ABI
scripts/build-all.sh                         # Linux host: Windows x86/x64 (MinGW) + Linux x86/x64/arm64/armv7
scripts/build-windows.ps1                    # Windows host: MSVC x86/x64/arm64
scripts/build-macos.sh                       # macOS: arm64 + x86_64 universal binaries
```
The `Jenkinsfile` builds and tests every platform on Jenkins (Linux Docker node, Windows node, optional macOS node); see [docs/JENKINS.md](docs/JENKINS.md).

On 32-bit Windows the stdcall export names are undecorated (`.def` file for MSVC, `--kill-at` for MinGW), matching the original C `mvci32.dll`.

## Status

- [x] All MINI-VCI protocol commands (connect, read/write, filters, periodic messages, IOCTL, programming voltage, version)
- [x] All 14 J2534 DLL functions, thread safe, with call logging
- [x] TCP remoting + Tailscale address discovery + allow list + token
- [x] Config tool and driver registration (Windows registry / Linux manifest)
- [ ] Testing on real hardware (MiniVCI + Techstream)
- [ ] Bluetooth ELM327 / vLinker MC+ backend
- [ ] Raw serial passthrough mode (remote vLinker for FORScan's ELM mode)

## Credits

- [falcon35180/MVCI-J2534](https://github.com/falcon35180/MVCI-J2534): reverse-engineered MINI-VCI protocol and the C driver this implementation is based on.
- [MCU-Innovations/opta-j2534-rs](https://github.com/MCU-Innovations/opta-j2534-rs): Rust J2534 driver framework; reference for the layering, 32-bit export handling and the Linux device manifest convention.
- [joeyoravec/j2534-logger](https://github.com/joeyoravec/j2534-logger): idea for J2534 call logging.
- [NOELV70/j2534-tcp](https://github.com/NOELV70/j2534-tcp): idea for carrying J2534 over TCP.
- [tarequeh/DES](https://github.com/tarequeh/DES): DES code used by the C driver (this project uses RustCrypto `des` and checks that the results match).
