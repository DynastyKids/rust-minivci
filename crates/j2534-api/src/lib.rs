//! Version-agnostic Rust model of the SAE J2534-1 v04.04 Pass-Thru API.
//!
//! Every backend (MiniVCI over USB, a remote device over TCP, a third-party
//! DLL, the loopback test device) implements [`PassThru`]. The C ABI shim
//! (`mvci-j2534`) and the TCP server only ever talk to this trait.

pub mod consts;
pub mod ffi;
pub mod loopback;
pub mod trace;
#[cfg(feature = "dll")]
pub mod dll;

use serde::{Deserialize, Serialize};
use std::fmt;

pub use consts::*;

/// A J2534 message (owned, platform independent form of `PASSTHRU_MSG`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Msg {
    pub protocol_id: u32,
    pub rx_status: u32,
    pub tx_flags: u32,
    pub timestamp: u32,
    pub extra_data_index: u32,
    pub data: Vec<u8>,
}

impl Msg {
    pub fn new(protocol_id: u32, tx_flags: u32, data: impl Into<Vec<u8>>) -> Self {
        let data = data.into();
        Self {
            protocol_id,
            tx_flags,
            extra_data_index: data.len() as u32,
            data,
            ..Default::default()
        }
    }
}

impl fmt::Display for Msg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{} rx=0x{:X} tx=0x{:X} ts={} len={}] {}",
            protocol_name(self.protocol_id),
            self.rx_status,
            self.tx_flags,
            self.timestamp,
            self.data.len(),
            hex(&self.data)
        )
    }
}

/// Space separated upper-case hex dump.
pub fn hex(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 3);
    for (i, b) in data.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02X}"));
    }
    s
}

/// J2534 error: a status code plus an optional human readable detail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    pub code: i32,
    pub detail: Option<String>,
}

impl Error {
    pub fn new(code: i32) -> Self {
        Self { code, detail: None }
    }
    pub fn with(code: i32, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: Some(detail.into()),
        }
    }
    pub fn failed(detail: impl Into<String>) -> Self {
        Self::with(ERR_FAILED, detail)
    }
    pub fn not_connected(detail: impl Into<String>) -> Self {
        Self::with(ERR_DEVICE_NOT_CONNECTED, detail)
    }
    /// Text for PassThruGetLastError.
    pub fn description(&self) -> String {
        match &self.detail {
            Some(d) => format!("{}: {}", error_text(self.code), d),
            None => error_text(self.code).to_string(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (0x{:02X})", self.description(), self.code)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        let code = match e.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => ERR_TIMEOUT,
            _ => ERR_DEVICE_NOT_CONNECTED,
        };
        Error::with(code, e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub firmware: String,
    pub dll: String,
    pub api: String,
}

/// Decoded IOCTL input (what `pInput` pointed to).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IoctlIn {
    None,
    /// GET_CONFIG (values ignored) / SET_CONFIG: (parameter, value) pairs
    Config(Vec<(u32, u32)>),
    /// FIVE_BAUD_INIT, ADD/DELETE_FUNCT_MSG_LOOKUP_TABLE
    Bytes(Vec<u8>),
    /// FAST_INIT
    Msg(Msg),
}

/// IOCTL result (what gets written to `pOutput` / back into `pInput`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IoctlOut {
    None,
    /// READ_VBATT / READ_PROG_VOLTAGE, in millivolts
    U32(u32),
    /// GET_CONFIG: parameter values, same order as the request
    Config(Vec<(u32, u32)>),
    /// FIVE_BAUD_INIT key bytes
    Bytes(Vec<u8>),
    /// FAST_INIT response message
    Msg(Msg),
}

/// The J2534 v04.04 API as a Rust trait.
///
/// Implementations do not need to be thread safe: callers wrap them in a mutex.
pub trait PassThru: Send {
    /// Short name used in logs.
    fn backend_name(&self) -> String;

    fn open(&mut self, name: Option<&str>) -> Result<u32>;
    fn close(&mut self, device_id: u32) -> Result<()>;
    fn connect(&mut self, device_id: u32, protocol_id: u32, flags: u32, baud_rate: u32) -> Result<u32>;
    fn disconnect(&mut self, channel_id: u32) -> Result<()>;
    /// Read up to `max` messages. Returns an empty vector when nothing is
    /// available within `timeout_ms` (the caller maps that to BUFFER_EMPTY / TIMEOUT).
    fn read_msgs(&mut self, channel_id: u32, max: u32, timeout_ms: u32) -> Result<Vec<Msg>>;
    /// Returns the number of messages written.
    fn write_msgs(&mut self, channel_id: u32, msgs: &[Msg], timeout_ms: u32) -> Result<u32>;
    fn start_periodic_msg(&mut self, channel_id: u32, msg: &Msg, interval_ms: u32) -> Result<u32>;
    fn stop_periodic_msg(&mut self, channel_id: u32, msg_id: u32) -> Result<()>;
    fn start_msg_filter(
        &mut self,
        channel_id: u32,
        filter_type: u32,
        mask: Option<&Msg>,
        pattern: Option<&Msg>,
        flow_control: Option<&Msg>,
    ) -> Result<u32>;
    fn stop_msg_filter(&mut self, channel_id: u32, filter_id: u32) -> Result<()>;
    fn set_programming_voltage(&mut self, device_id: u32, pin: u32, voltage: u32) -> Result<()>;
    fn read_version(&mut self, device_id: u32) -> Result<Version>;
    fn ioctl(&mut self, handle_id: u32, ioctl_id: u32, input: IoctlIn) -> Result<IoctlOut>;
}

impl<T: PassThru + ?Sized> PassThru for Box<T> {
    fn backend_name(&self) -> String {
        (**self).backend_name()
    }
    fn open(&mut self, name: Option<&str>) -> Result<u32> {
        (**self).open(name)
    }
    fn close(&mut self, device_id: u32) -> Result<()> {
        (**self).close(device_id)
    }
    fn connect(&mut self, d: u32, p: u32, f: u32, b: u32) -> Result<u32> {
        (**self).connect(d, p, f, b)
    }
    fn disconnect(&mut self, c: u32) -> Result<()> {
        (**self).disconnect(c)
    }
    fn read_msgs(&mut self, c: u32, m: u32, t: u32) -> Result<Vec<Msg>> {
        (**self).read_msgs(c, m, t)
    }
    fn write_msgs(&mut self, c: u32, msgs: &[Msg], t: u32) -> Result<u32> {
        (**self).write_msgs(c, msgs, t)
    }
    fn start_periodic_msg(&mut self, c: u32, m: &Msg, i: u32) -> Result<u32> {
        (**self).start_periodic_msg(c, m, i)
    }
    fn stop_periodic_msg(&mut self, c: u32, id: u32) -> Result<()> {
        (**self).stop_periodic_msg(c, id)
    }
    fn start_msg_filter(&mut self, c: u32, t: u32, m: Option<&Msg>, p: Option<&Msg>, f: Option<&Msg>) -> Result<u32> {
        (**self).start_msg_filter(c, t, m, p, f)
    }
    fn stop_msg_filter(&mut self, c: u32, id: u32) -> Result<()> {
        (**self).stop_msg_filter(c, id)
    }
    fn set_programming_voltage(&mut self, d: u32, p: u32, v: u32) -> Result<()> {
        (**self).set_programming_voltage(d, p, v)
    }
    fn read_version(&mut self, d: u32) -> Result<Version> {
        (**self).read_version(d)
    }
    fn ioctl(&mut self, h: u32, id: u32, input: IoctlIn) -> Result<IoctlOut> {
        (**self).ioctl(h, id, input)
    }
}

/// Microsecond timestamp source shared by backends that have to synthesise
/// `PASSTHRU_MSG::Timestamp` (free running 32-bit counter, wraps ~71 min).
pub fn timestamp_us() -> u32 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_micros() as u32
}
