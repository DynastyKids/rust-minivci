//! Configuration shared by the J2534 DLL, the server and the config UI.
//!
//! Location (first match wins):
//! 1. `$MVCI_J2534_CONFIG`
//! 2. Windows: `%ProgramData%\MiniVCI-RS\config.toml` (readable by 32- and 64-bit hosts)
//!    macOS:   `~/Library/Application Support/MiniVCI-RS/config.toml`
//!    Linux:   `$XDG_CONFIG_HOME/minivci-rs/config.toml`, then `/etc/minivci-rs/config.toml`
use j2534_net::DEFAULT_PORT;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use vci_link::LinkSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// MINI-VCI on a local USB (FTDI) serial port.
    #[default]
    Usb,
    /// Remote device shared by `mvci-server` (Tailscale / LAN).
    Remote,
    /// Forward to another vendor's J2534 DLL (logger / share any device).
    Dll,
    /// ELM327 / STN adapters such as vLinker MC+ over Bluetooth (reserved).
    Elm327,
    /// Echo device for testing without hardware.
    Loopback,
    /// MINI-VCI protocol simulator (tests the full driver stack).
    MvciSim,
}

impl Mode {
    pub const ALL: [Mode; 6] = [Mode::Usb, Mode::Remote, Mode::Dll, Mode::Elm327, Mode::Loopback, Mode::MvciSim];
    pub fn label(self) -> &'static str {
        match self {
            Mode::Usb => "MiniVCI 本地 USB",
            Mode::Remote => "远程 TCP/IP (Tailscale)",
            Mode::Dll => "转发第三方 J2534 DLL",
            Mode::Elm327 => "蓝牙 ELM327/vLinker (预留)",
            Mode::Loopback => "回环测试 (无硬件)",
            Mode::MvciSim => "MiniVCI 协议模拟器",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UsbCfg {
    pub link: LinkSpec,
}
impl Default for UsbCfg {
    fn default() -> Self {
        Self { link: LinkSpec::serial_auto(115_200) }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteCfg {
    /// Tailscale IP (100.x.y.z), MagicDNS name or any reachable host.
    pub host: String,
    pub port: u16,
    pub token: String,
    pub connect_timeout_ms: u64,
}
impl Default for RemoteCfg {
    fn default() -> Self {
        Self { host: String::new(), port: DEFAULT_PORT, token: String::new(), connect_timeout_ms: 5000 }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DllCfg {
    pub library: String,
}

/// Reserved for ELM327 / STN11xx / STN21xx adapters (vLinker MC+, OBDLink…).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ElmCfg {
    /// Bluetooth SPP shows up as a serial port; BLE is `kind = "ble"`.
    pub link: LinkSpec,
}
impl Default for ElmCfg {
    fn default() -> Self {
        Self { link: LinkSpec::Serial { port: "COM6".into(), baud: 115_200 } }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LogCfg {
    pub enabled: bool,
    /// error | warn | info | debug | trace  (trace = raw MINI-VCI packets)
    pub level: String,
    /// Empty = `<temp>/mvci-j2534.log`
    pub file: String,
}
impl Default for LogCfg {
    fn default() -> Self {
        Self { enabled: false, level: "info".into(), file: String::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerCfg {
    /// "tailscale" = first local Tailscale address, or an explicit IP, or "0.0.0.0".
    pub bind: String,
    pub port: u16,
    pub token: String,
    /// CIDR allow list; default Tailscale ranges + loopback.
    pub allow: Vec<String>,
    /// Which local backend to share: usb | dll | loopback | mvci-sim
    pub device: Mode,
}
impl Default for ServerCfg {
    fn default() -> Self {
        Self {
            bind: "tailscale".into(),
            port: DEFAULT_PORT,
            token: String::new(),
            allow: j2534_net::cidr::Cidr::defaults().iter().map(|c| c.to_string()).collect(),
            device: Mode::Usb,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub usb: UsbCfg,
    pub remote: RemoteCfg,
    pub dll: DllCfg,
    pub elm327: ElmCfg,
    pub log: LogCfg,
    pub server: ServerCfg,
}

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where the config is read from / written to.
pub fn config_path() -> PathBuf {
    if let Some(p) = env("MVCI_J2534_CONFIG") {
        return p;
    }
    if cfg!(windows) {
        let base = env("ProgramData").unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        return base.join("MiniVCI-RS").join("config.toml");
    }
    if cfg!(target_os = "macos") {
        if let Some(h) = env("HOME") {
            return h.join("Library/Application Support/MiniVCI-RS/config.toml");
        }
    }
    let user = env("XDG_CONFIG_HOME")
        .or_else(|| env("HOME").map(|h| h.join(".config")))
        .map(|d| d.join("minivci-rs").join("config.toml"));
    match user {
        Some(p) if p.exists() => p,
        _ if PathBuf::from("/etc/minivci-rs/config.toml").exists() => "/etc/minivci-rs/config.toml".into(),
        Some(p) => p,
        None => "/etc/minivci-rs/config.toml".into(),
    }
}

impl Config {
    pub fn load() -> Self {
        Self::load_from(&config_path()).unwrap_or_default()
    }
    pub fn load_from(p: &std::path::Path) -> Result<Self, String> {
        let s = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        toml::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))
    }
    pub fn save(&self) -> Result<PathBuf, String> {
        let p = config_path();
        self.save_to(&p)?;
        Ok(p)
    }
    pub fn save_to(&self, p: &std::path::Path) -> Result<(), String> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let s = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(p, s).map_err(|e| format!("{}: {e}", p.display()))
    }
    pub fn log_file(&self) -> PathBuf {
        if self.log.file.trim().is_empty() {
            std::env::temp_dir().join("mvci-j2534.log")
        } else {
            PathBuf::from(&self.log.file)
        }
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.mode = Mode::Remote;
        c.remote.host = "100.64.1.2".into();
        let s = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(back.mode, Mode::Remote);
        assert_eq!(back.remote.host, "100.64.1.2");
        // partial file works
        let p: Config = toml::from_str("mode = \"loopback\"\n[usb.link]\nkind=\"serial\"\nport=\"COM3\"\nbaud=115200\n").unwrap();
        assert_eq!(p.mode, Mode::Loopback);
        assert_eq!(p.usb.link, vci_link::LinkSpec::Serial { port: "COM3".into(), baud: 115200 });
    }
}
