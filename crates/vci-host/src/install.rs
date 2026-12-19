//! Register the J2534 library so diagnostic software (Techstream, FORScan,
//! Xentry, ODIS, …) lists it as a local pass-thru device.
//!
//! * Windows: `HKLM\SOFTWARE\PassThruSupport.04.04\MiniVCI-RS` in the 32-bit
//!   registry view (for 32-bit apps such as Techstream) and/or the 64-bit view.
//! * Linux / macOS: TOML manifest in `/usr/share/passthru/0404/devices/`
//!   (the convention used by opta-j2534-rs).

pub const KEY_NAME: &str = "MiniVCI-RS";
pub const DEVICE_NAME: &str = "MiniVCI-RS J2534";
pub const VENDOR: &str = "MiniVCI-RS (open source)";
pub const PROTOCOLS: &str = "J1850VPW:1, J1850PWM:1, CAN:1, ISO9141:1, ISO14230:1, ISO15765:1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Bits32,
    Bits64,
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            View::Bits32 => "32 位",
            View::Bits64 => "64 位",
        }
    }
}

/// Contents of a `.reg` file equivalent to [`register`].
pub fn reg_file(dll: &str, config_app: &str, view: View) -> String {
    let node = match view {
        View::Bits32 => r"SOFTWARE\WOW6432Node",
        View::Bits64 => "SOFTWARE",
    };
    let esc = |s: &str| s.replace('\\', "\\\\");
    let mut s = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    s += &format!("[HKEY_LOCAL_MACHINE\\{node}\\PassThruSupport.04.04\\{KEY_NAME}]\r\n");
    s += &format!("\"Name\"=\"{DEVICE_NAME}\"\r\n\"Vendor\"=\"{VENDOR}\"\r\n");
    s += &format!("\"FunctionLibrary\"=\"{}\"\r\n\"ConfigApplication\"=\"{}\"\r\n", esc(dll), esc(config_app));
    s += &format!("\"APIVersion\"=\"04.04\"\r\n\"ProductVersion\"=\"{}\"\r\n", env!("CARGO_PKG_VERSION"));
    s += &format!("\"ProtocolsSupported\"=\"{PROTOCOLS}\"\r\n");
    for (k, v) in dword_values() {
        s += &format!("\"{k}\"=dword:{v:08x}\r\n");
    }
    s
}

fn dword_values() -> [(&'static str, u32); 11] {
    [
        ("CAN", 1),
        ("ISO15765", 1),
        ("ISO9141", 1),
        ("ISO14230", 1),
        ("J1850VPW", 1),
        ("J1850PWM", 1),
        ("SCI_A_ENGINE", 0),
        ("SCI_A_TRANS", 0),
        ("SCI_B_ENGINE", 0),
        ("SCI_B_TRANS", 0),
        ("DeviceId", 0),
    ]
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::enums::*;
    use winreg::RegKey;

    fn flag(v: View) -> u32 {
        match v {
            View::Bits32 => KEY_WOW64_32KEY,
            View::Bits64 => KEY_WOW64_64KEY,
        }
    }

    pub fn register(dll: &str, config_app: &str, view: View) -> Result<(), String> {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let path = format!(r"SOFTWARE\PassThruSupport.04.04\{KEY_NAME}");
        let (k, _) = hklm
            .create_subkey_with_flags(&path, KEY_WRITE | flag(view))
            .map_err(|e| format!("写注册表失败（需要管理员权限）: {e}"))?;
        let set = |n: &str, v: &str| k.set_value(n, &v.to_string()).map_err(|e| e.to_string());
        set("Name", DEVICE_NAME)?;
        set("Vendor", VENDOR)?;
        set("FunctionLibrary", dll)?;
        set("ConfigApplication", config_app)?;
        set("APIVersion", "04.04")?;
        set("ProductVersion", env!("CARGO_PKG_VERSION"))?;
        set("ProtocolsSupported", PROTOCOLS)?;
        for (n, v) in dword_values() {
            k.set_value(n, &v).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn unregister(view: View) -> Result<(), String> {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let base = hklm
            .open_subkey_with_flags(r"SOFTWARE\PassThruSupport.04.04", KEY_ALL_ACCESS | flag(view))
            .map_err(|e| e.to_string())?;
        base.delete_subkey_all(KEY_NAME).map_err(|e| format!("删除失败（需要管理员权限）: {e}"))
    }

    pub fn status(view: View) -> Option<String> {
        RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(format!(r"SOFTWARE\PassThruSupport.04.04\{KEY_NAME}"), KEY_READ | flag(view))
            .ok()
            .and_then(|k| k.get_value::<String, _>("FunctionLibrary").ok())
    }

    /// Other J2534 devices already installed (name, library).
    pub fn list_devices(view: View) -> Vec<(String, String)> {
        let Ok(base) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SOFTWARE\PassThruSupport.04.04", KEY_READ | flag(view))
        else {
            return Vec::new();
        };
        base.enum_keys()
            .flatten()
            .filter_map(|n| {
                let k = base.open_subkey(&n).ok()?;
                let name: String = k.get_value("Name").unwrap_or(n.clone());
                let lib: String = k.get_value("FunctionLibrary").ok()?;
                Some((name, lib))
            })
            .collect()
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    const DIR: &str = "/usr/share/passthru/0404/devices";
    fn manifest() -> String {
        format!("{DIR}/minivci-rs.toml")
    }

    pub fn register(lib: &str, config_app: &str, _view: View) -> Result<(), String> {
        std::fs::create_dir_all(DIR).map_err(|e| format!("{DIR}: {e} (需要 sudo)"))?;
        let body = format!(
            "# generated by MiniVCI-RS\nname = \"{DEVICE_NAME}\"\nvendor = \"{VENDOR}\"\nlibrary = \"{lib}\"\n\
             config_application = \"{config_app}\"\nprotocols = [\"J1850VPW\", \"J1850PWM\", \"CAN\", \"ISO9141\", \"ISO14230\", \"ISO15765\"]\n"
        );
        std::fs::write(manifest(), body).map_err(|e| format!("{}: {e} (需要 sudo)", manifest()))
    }
    pub fn unregister(_view: View) -> Result<(), String> {
        std::fs::remove_file(manifest()).map_err(|e| e.to_string())
    }
    pub fn status(_view: View) -> Option<String> {
        let s = std::fs::read_to_string(manifest()).ok()?;
        s.lines()
            .find_map(|l| l.strip_prefix("library = ").map(|v| v.trim_matches('"').to_string()))
    }
    pub fn list_devices(_view: View) -> Vec<(String, String)> {
        Vec::new()
    }
}

pub use imp::{list_devices, register, status, unregister};

/// Library file name for this platform / architecture.
pub fn library_file_name(view: View) -> &'static str {
    if cfg!(windows) {
        match view {
            View::Bits32 => "mvci_j2534_x86.dll",
            View::Bits64 if cfg!(target_arch = "aarch64") => "mvci_j2534_arm64.dll",
            View::Bits64 => "mvci_j2534_x64.dll",
        }
    } else if cfg!(target_os = "macos") {
        "libmvci_j2534.dylib"
    } else {
        "libmvci_j2534.so"
    }
}
