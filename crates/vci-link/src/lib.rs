//! Physical links to vehicle interfaces.
//!
//! A [`Link`] is a plain byte pipe with timeouts. Device drivers (MiniVCI
//! today, ELM327/STN adapters such as vLinker MC+ later) speak their own
//! protocol on top of it and never care whether the bytes travel over
//!
//! * a USB-serial chip (MiniVCI = FTDI FT232, 115200 8N1),
//! * a Bluetooth Classic SPP virtual COM port (Windows `COMx`,
//!   Linux `/dev/rfcommN`, macOS `/dev/cu.<name>`): identical to serial,
//! * a raw TCP socket (Wi-Fi OBD adapters, ser2net, USB-over-IP bridges),
//! * Bluetooth LE GATT (reserved, feature `ble`).

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

pub trait Link: Send {
    fn describe(&self) -> String;
    fn write_all(&mut self, buf: &[u8]) -> io::Result<()>;
    /// Read whatever is available, waiting at most `timeout`. Returns `Ok(0)` on timeout.
    fn read_some(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
    /// Discard pending input.
    fn purge(&mut self) -> io::Result<()>;
    fn set_dtr(&mut self, _on: bool) -> io::Result<()> {
        Ok(())
    }
    fn set_rts(&mut self, _on: bool) -> io::Result<()> {
        Ok(())
    }

    /// Fill `buf` completely or fail with `TimedOut`.
    fn read_exact_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        let mut got = 0;
        while got < buf.len() {
            let now = Instant::now();
            if now >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("read timeout ({got}/{} bytes)", buf.len()),
                ));
            }
            got += self.read_some(&mut buf[got..], deadline - now)?;
        }
        Ok(())
    }
}

/// How to reach the adapter. Serialised into the config file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LinkSpec {
    /// USB serial or Bluetooth SPP port. `port = "auto"` picks the first
    /// port matching `usb_match` (e.g. FTDI with product "M-VCI").
    Serial { port: String, baud: u32 },
    /// Raw TCP byte stream.
    Tcp { host: String, port: u16 },
    /// Bluetooth LE (reserved).
    Ble { name: String },
}

impl LinkSpec {
    pub fn serial_auto(baud: u32) -> Self {
        LinkSpec::Serial { port: "auto".into(), baud }
    }
}

/// Criteria for `port = "auto"`.
#[derive(Clone, Debug)]
pub struct UsbMatch {
    pub vid: Option<u16>,
    pub product_contains: Vec<&'static str>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PortInfo {
    pub name: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub product: Option<String>,
    pub manufacturer: Option<String>,
    pub serial: Option<String>,
    pub bluetooth: bool,
}

impl PortInfo {
    pub fn label(&self) -> String {
        let mut s = self.name.clone();
        if let (Some(v), Some(p)) = (self.vid, self.pid) {
            s.push_str(&format!("  [{v:04X}:{p:04X}]"));
        }
        if let Some(p) = &self.product {
            s.push_str(&format!("  {p}"));
        }
        if self.bluetooth {
            s.push_str("  (Bluetooth)");
        }
        s
    }
}

pub fn list_ports() -> Vec<PortInfo> {
    let ports = match serialport::available_ports() {
        Ok(p) => p,
        Err(e) => {
            log::warn!("cannot enumerate serial ports: {e}");
            return Vec::new();
        }
    };
    ports
        .into_iter()
        .map(|p| {
            let mut info = PortInfo { name: p.port_name.clone(), ..Default::default() };
            match p.port_type {
                serialport::SerialPortType::UsbPort(u) => {
                    info.vid = Some(u.vid);
                    info.pid = Some(u.pid);
                    info.product = u.product;
                    info.manufacturer = u.manufacturer;
                    info.serial = u.serial_number;
                }
                serialport::SerialPortType::BluetoothPort => info.bluetooth = true,
                _ => {}
            }
            info
        })
        .collect()
}

pub fn find_port(m: &UsbMatch) -> Option<PortInfo> {
    let ports = list_ports();
    let vid_ok = |p: &PortInfo| m.vid.is_none_or(|v| p.vid == Some(v));
    let prod_ok = |p: &PortInfo| {
        let prod = p.product.clone().unwrap_or_default().to_ascii_uppercase();
        m.product_contains.iter().any(|s| prod.contains(&s.to_ascii_uppercase()))
    };
    ports
        .iter()
        .find(|p| vid_ok(p) && prod_ok(p))
        .or_else(|| ports.iter().find(|p| m.vid.is_some() && vid_ok(p)))
        .cloned()
}

pub fn open(spec: &LinkSpec, auto: Option<&UsbMatch>) -> io::Result<Box<dyn Link>> {
    match spec {
        LinkSpec::Serial { port, baud } => {
            let name = if port.eq_ignore_ascii_case("auto") || port.is_empty() {
                let m = auto.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no auto-detect rule"))?;
                find_port(m)
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "adapter not found on any serial port"))?
                    .name
            } else {
                port.clone()
            };
            Ok(Box::new(SerialLink::open(&name, *baud)?))
        }
        LinkSpec::Tcp { host, port } => Ok(Box::new(TcpLink::open(host, *port)?)),
        LinkSpec::Ble { name } => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("Bluetooth LE link to '{name}' is reserved and not implemented yet"),
        )),
    }
}

// ── Serial (USB FTDI/CDC, Bluetooth SPP) ────────────────────────────────────

pub struct SerialLink {
    name: String,
    port: Box<dyn serialport::SerialPort>,
}

impl SerialLink {
    pub fn open(name: &str, baud: u32) -> io::Result<Self> {
        let port = serialport::new(name, baud)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .flow_control(serialport::FlowControl::None)
            .timeout(Duration::from_millis(50))
            .open()
            .map_err(io::Error::from)?;
        Ok(Self { name: name.to_string(), port })
    }
}

impl Link for SerialLink {
    fn describe(&self) -> String {
        format!("serial:{}", self.name)
    }
    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.port.write_all(buf)?;
        self.port.flush()
    }
    fn read_some(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.port.set_timeout(timeout.max(Duration::from_millis(1))).map_err(io::Error::from)?;
        match self.port.read(buf) {
            Ok(n) => Ok(n),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Ok(0),
            Err(e) => Err(e),
        }
    }
    fn purge(&mut self) -> io::Result<()> {
        self.port.clear(serialport::ClearBuffer::Input).map_err(io::Error::from)
    }
    fn set_dtr(&mut self, on: bool) -> io::Result<()> {
        self.port.write_data_terminal_ready(on).map_err(io::Error::from)
    }
    fn set_rts(&mut self, on: bool) -> io::Result<()> {
        self.port.write_request_to_send(on).map_err(io::Error::from)
    }
}

// ── Raw TCP ─────────────────────────────────────────────────────────────────

pub struct TcpLink {
    peer: String,
    s: TcpStream,
}

impl TcpLink {
    pub fn open(host: &str, port: u16) -> io::Result<Self> {
        let addr = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "cannot resolve host"))?;
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
        s.set_nodelay(true)?;
        Ok(Self { peer: format!("{host}:{port}"), s })
    }
}

impl Link for TcpLink {
    fn describe(&self) -> String {
        format!("tcp:{}", self.peer)
    }
    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.s.write_all(buf)
    }
    fn read_some(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.s.set_read_timeout(Some(timeout.max(Duration::from_millis(1))))?;
        match self.s.read(buf) {
            Ok(0) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "connection closed")),
            Ok(n) => Ok(n),
            Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => Ok(0),
            Err(e) => Err(e),
        }
    }
    fn purge(&mut self) -> io::Result<()> {
        let mut b = [0u8; 512];
        while self.read_some(&mut b, Duration::from_millis(1))? > 0 {}
        Ok(())
    }
}

// ── In-memory pipe (tests / simulators) ─────────────────────────────────────

pub mod mem {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};

    /// One end of an in-memory duplex byte pipe.
    pub struct MemLink {
        tx: Sender<Vec<u8>>,
        rx: Receiver<Vec<u8>>,
        pending: Vec<u8>,
    }

    pub fn pair() -> (MemLink, MemLink) {
        let (a_tx, b_rx) = channel();
        let (b_tx, a_rx) = channel();
        (
            MemLink { tx: a_tx, rx: a_rx, pending: Vec::new() },
            MemLink { tx: b_tx, rx: b_rx, pending: Vec::new() },
        )
    }

    impl Link for MemLink {
        fn describe(&self) -> String {
            "mem".into()
        }
        fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
            self.tx.send(buf.to_vec()).map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "peer gone"))
        }
        fn read_some(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
            if self.pending.is_empty() {
                match self.rx.recv_timeout(timeout) {
                    Ok(v) => self.pending = v,
                    Err(RecvTimeoutError::Timeout) => return Ok(0),
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "peer gone"))
                    }
                }
            }
            let n = buf.len().min(self.pending.len());
            buf[..n].copy_from_slice(&self.pending[..n]);
            self.pending.drain(..n);
            Ok(n)
        }
        fn purge(&mut self) -> io::Result<()> {
            self.pending.clear();
            while self.rx.try_recv().is_ok() {}
            Ok(())
        }
    }
}
