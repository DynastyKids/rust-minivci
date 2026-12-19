//! J2534 backend for the MINI-VCI. Behaviour follows mvci32.c, with its
//! known bugs fixed (GET/SET_CONFIG list indexing, filter length selection,
//! FIVE_BAUD/FAST_INIT output pointer, FUNCT_MSG_LOOKUP_TABLE return code,
//! partial READ_MSGS, real timeouts).
use crate::protocol::*;
use j2534_api::*;
use log::{debug, trace, warn};
use std::time::{Duration, Instant};
use vci_link::{Link, LinkSpec, UsbMatch};

/// Read/write timeout of one command exchange (MVCI_TIMEOUT in the C driver).
pub const CMD_TIMEOUT: Duration = Duration::from_millis(5500);
/// Settle time after toggling DTR (MVCI_RESET_SLEEP).
pub const RESET_SLEEP: Duration = Duration::from_millis(400);
pub const MAX_CHANNELS: usize = 3;
pub const MAX_FILTERS: usize = 100;
pub const MAX_PERIODIC: usize = MAX_CHANNELS * 10;
pub const MAX_MSG: usize = ffi::PASSTHRU_MSG_DATA_SIZE;
pub const DLL_VERSION: &str = concat!("MiniVCI-RS ", env!("CARGO_PKG_VERSION"));
const DEVICE_ID: u32 = 1;

/// Auto-detect rule: FTDI FT232 with USB description "M-VCI".
pub fn usb_match() -> UsbMatch {
    UsbMatch { vid: Some(0x0403), product_contains: vec!["M-VCI", "MVCI", "MINI-VCI"] }
}

pub struct Mvci {
    spec: LinkSpec,
    link: Option<Box<dyn Link>>,
    cipher: Option<Cipher>,
    /// (channel id, protocol id)
    channels: Vec<(u32, u32)>,
    /// (filter id, protocol id)
    filters: Vec<(u32, u32)>,
    /// (periodic msg id, protocol id)
    periodic: Vec<(u32, u32)>,
    next_id: u32,
    firmware: String,
}

impl Mvci {
    pub fn new(spec: LinkSpec) -> Self {
        Self {
            spec,
            link: None,
            cipher: None,
            channels: Vec::new(),
            filters: Vec::new(),
            periodic: Vec::new(),
            next_id: 0x100,
            firmware: String::new(),
        }
    }

    /// Use an already opened link (tests, simulators, custom transports).
    pub fn with_link(link: Box<dyn Link>) -> Self {
        let mut s = Self::new(LinkSpec::Serial { port: link.describe(), baud: 115_200 });
        s.link = Some(link);
        s
    }

    fn new_id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(0x100);
        self.next_id
    }

    fn link(&mut self) -> Result<&mut Box<dyn Link>> {
        self.link.as_mut().ok_or_else(|| Error::new(ERR_DEVICE_NOT_CONNECTED))
    }

    fn is_open(&self) -> bool {
        self.cipher.is_some()
    }

    fn check_open(&self) -> Result<()> {
        if self.is_open() { Ok(()) } else { Err(Error::new(ERR_DEVICE_NOT_CONNECTED)) }
    }

    fn check_device(&self, device_id: u32) -> Result<()> {
        self.check_open()?;
        if device_id != DEVICE_ID {
            return Err(Error::new(ERR_INVALID_DEVICE_ID));
        }
        Ok(())
    }

    fn proto_of(&self, channel_id: u32) -> Result<u32> {
        self.check_open()?;
        self.channels
            .iter()
            .find(|(c, _)| *c == channel_id && channel_id != 0)
            .map(|(_, p)| *p)
            .ok_or_else(|| Error::new(ERR_INVALID_CHANNEL_ID))
    }

    /// Send one command and read its reply.
    fn exchange(&mut self, payload: &[u8], encrypt_tx: bool, decrypt_rx: bool) -> Result<Vec<u8>> {
        let tx_cipher = if encrypt_tx { self.cipher.clone() } else { None };
        let rx_cipher = if decrypt_rx { self.cipher.clone() } else { None };
        let pkt = encode(payload, tx_cipher.as_ref());
        trace!("MVCI TX {}", hex(payload));
        let link = self.link()?;
        link.write_all(&pkt)?;
        let mut hdr = [0u8; 2];
        link.read_exact_timeout(&mut hdr, CMD_TIMEOUT)?;
        let total = u16::from_le_bytes(hdr) as usize;
        if !(5..=MAX_MSG + 512).contains(&total) {
            let _ = link.purge();
            return Err(Error::failed(format!("bad packet length {total}")));
        }
        let mut body = vec![0u8; total - 2];
        link.read_exact_timeout(&mut body, CMD_TIMEOUT)?;
        let (resp, ok) = decode_body(hdr, body, rx_cipher.as_ref()).map_err(Error::failed)?;
        if !ok {
            warn!("MVCI checksum mismatch on reply to cmd 0x{:02X}", payload[0]);
        }
        trace!("MVCI RX {}", hex(&resp));
        Ok(resp)
    }

    /// Exchange where the reply is `[cmd, status]`.
    fn status_cmd(&mut self, payload: &[u8]) -> Result<()> {
        let r = self.exchange(payload, true, true)?;
        status_of(&r)
    }

    fn cmd_proto(cmd: u8, proto: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity(32);
        v.push(cmd);
        v.extend_from_slice(&proto.to_le_bytes());
        v
    }

    fn ioctl_hdr(ioctl: u32, proto: u32) -> Vec<u8> {
        let mut v = vec![CMD_IOCTL, ioctl as u8];
        v.extend_from_slice(&proto.to_le_bytes());
        v
    }

    fn reset_state(&mut self) {
        self.cipher = None;
        self.link = None;
        self.channels.clear();
        self.filters.clear();
        self.periodic.clear();
    }

    fn open_link(&mut self) -> Result<()> {
        if self.link.is_some() {
            return Ok(());
        }
        let m = usb_match();
        let mut link = vci_link::open(&self.spec, Some(&m))
            .map_err(|e| Error::not_connected(format!("{e}")))?;
        debug!("MVCI link opened: {}", link.describe());
        // Same reset dance as the C driver: purge, RTS low, pulse DTR.
        let _ = link.purge();
        let _ = link.set_rts(false);
        std::thread::sleep(Duration::from_millis(1));
        let _ = link.set_dtr(true);
        std::thread::sleep(Duration::from_millis(1));
        let _ = link.set_dtr(false);
        std::thread::sleep(RESET_SLEEP);
        link.write_all(&RESET_PACKET)?;
        std::thread::sleep(Duration::from_millis(100));
        let _ = link.purge();
        self.link = Some(link);
        Ok(())
    }
}

fn status_of(r: &[u8]) -> Result<()> {
    if r.len() == 2 {
        match r[1] as i32 {
            STATUS_NOERROR => Ok(()),
            code => Err(Error::new(code)),
        }
    } else {
        Err(Error::failed(format!("unexpected reply {}", hex(r))))
    }
}

impl Drop for Mvci {
    fn drop(&mut self) {
        if self.is_open() {
            let _ = self.close(DEVICE_ID);
        }
    }
}

impl PassThru for Mvci {
    fn backend_name(&self) -> String {
        match &self.link {
            Some(l) => format!("mvci:{}", l.describe()),
            None => format!("mvci:{:?}", self.spec),
        }
    }

    fn open(&mut self, _name: Option<&str>) -> Result<u32> {
        if self.is_open() {
            return Err(Error::new(ERR_DEVICE_IN_USE));
        }
        let r = (|| {
            self.open_link()?;
            let mut p = vec![CMD_OPEN_ENC];
            p.extend_from_slice(OPEN_NAME);
            let r = self.exchange(&p, false, false)?;
            if r.len() > 8 && r[0] == 1 {
                let key: [u8; 8] = r[1..9].try_into().unwrap();
                self.cipher = Some(Cipher::new(&key));
                Ok(DEVICE_ID)
            } else {
                Err(Error::not_connected(format!("handshake rejected: {}", hex(&r))))
            }
        })();
        if r.is_err() {
            self.reset_state();
        }
        r
    }

    fn close(&mut self, device_id: u32) -> Result<()> {
        self.check_device(device_id)?;
        // The C driver encrypts the request but reads the reply in clear.
        let r = self.exchange(&[CMD_CLOSE_ENC], true, false);
        self.reset_state();
        r.map(|_| ())
    }

    fn connect(&mut self, device_id: u32, protocol_id: u32, flags: u32, baud_rate: u32) -> Result<u32> {
        self.check_device(device_id)?;
        if self.channels.len() >= MAX_CHANNELS {
            return Err(Error::with(ERR_EXCEEDED_LIMIT, "max 3 channels"));
        }
        if self.channels.iter().any(|(_, p)| *p == protocol_id) {
            return Err(Error::new(ERR_CHANNEL_IN_USE));
        }
        let mut p = Self::cmd_proto(CMD_CONNECT, protocol_id);
        p.extend_from_slice(&flags.to_le_bytes());
        p.extend_from_slice(&baud_rate.to_le_bytes());
        self.status_cmd(&p)?;
        let id = self.new_id();
        self.channels.push((id, protocol_id));
        Ok(id)
    }

    fn disconnect(&mut self, channel_id: u32) -> Result<()> {
        let proto = self.proto_of(channel_id)?;
        self.status_cmd(&Self::cmd_proto(CMD_DISCONNECT, proto))?;
        self.channels.retain(|(c, _)| *c != channel_id);
        self.filters.retain(|(_, p)| *p != proto);
        self.periodic.retain(|(_, p)| *p != proto);
        Ok(())
    }

    fn read_msgs(&mut self, channel_id: u32, max: u32, timeout_ms: u32) -> Result<Vec<Msg>> {
        let proto = self.proto_of(channel_id)?;
        let req = Self::cmd_proto(CMD_READMSG, proto);
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let mut out = Vec::new();
        while out.len() < max as usize {
            let r = self.exchange(&req, true, true)?;
            if r.len() >= 9 {
                let data = r[9..].to_vec();
                out.push(Msg {
                    protocol_id: proto,
                    rx_status: le32(&r[1..5]),
                    tx_flags: 0,
                    timestamp: timestamp_us(),
                    extra_data_index: le32(&r[5..9]).min(data.len() as u32),
                    data,
                });
                continue;
            }
            match status_of(&r) {
                Err(e) if e.code == ERR_BUFFER_EMPTY => {
                    if !out.is_empty() || Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(e) if !out.is_empty() => {
                    debug!("READMSG stopped after {} msgs: {e}", out.len());
                    break;
                }
                Err(e) => return Err(e),
                Ok(()) => break,
            }
        }
        Ok(out)
    }

    fn write_msgs(&mut self, channel_id: u32, msgs: &[Msg], _timeout_ms: u32) -> Result<u32> {
        let proto = self.proto_of(channel_id)?;
        let mut written = 0;
        for m in msgs {
            if m.protocol_id != proto {
                return Err(Error::new(ERR_MSG_PROTOCOL_ID));
            }
            if m.data.len() > MAX_MSG {
                return Err(Error::new(ERR_INVALID_MSG));
            }
            let mut p = Self::cmd_proto(CMD_WRITEMSG, proto);
            p.extend_from_slice(&m.tx_flags.to_le_bytes());
            p.extend_from_slice(&m.data);
            if let Err(e) = self.status_cmd(&p) {
                if written > 0 {
                    warn!("WRITEMSG failed after {written} msgs: {e}");
                }
                return Err(e);
            }
            written += 1;
        }
        Ok(written)
    }

    fn start_periodic_msg(&mut self, channel_id: u32, msg: &Msg, interval_ms: u32) -> Result<u32> {
        let proto = self.proto_of(channel_id)?;
        if self.periodic.len() >= MAX_PERIODIC {
            return Err(Error::new(ERR_EXCEEDED_LIMIT));
        }
        if msg.data.len() > MAX_MSG {
            return Err(Error::new(ERR_INVALID_MSG));
        }
        if msg.protocol_id != proto {
            return Err(Error::new(ERR_MSG_PROTOCOL_ID));
        }
        let id = self.new_id();
        let mut p = Self::cmd_proto(CMD_STARTPERIODICMSG, proto);
        p.extend_from_slice(&id.to_le_bytes());
        p.extend_from_slice(&msg.tx_flags.to_le_bytes());
        p.extend_from_slice(&interval_ms.to_le_bytes());
        p.extend_from_slice(&msg.data);
        self.status_cmd(&p)?;
        self.periodic.push((id, proto));
        Ok(id)
    }

    fn stop_periodic_msg(&mut self, channel_id: u32, msg_id: u32) -> Result<()> {
        let proto = self.proto_of(channel_id)?;
        match self.periodic.iter().find(|(m, _)| *m == msg_id) {
            None => return Err(Error::new(ERR_INVALID_MSG_ID)),
            Some((_, p)) if *p != proto => return Err(Error::new(ERR_INVALID_CHANNEL_ID)),
            _ => {}
        }
        let mut p = Self::cmd_proto(CMD_STOPPERIODICMSG, proto);
        p.extend_from_slice(&msg_id.to_le_bytes());
        self.status_cmd(&p)?;
        self.periodic.retain(|(m, _)| *m != msg_id);
        Ok(())
    }

    fn start_msg_filter(
        &mut self,
        channel_id: u32,
        filter_type: u32,
        mask: Option<&Msg>,
        pattern: Option<&Msg>,
        flow_control: Option<&Msg>,
    ) -> Result<u32> {
        let proto = self.proto_of(channel_id)?;
        if self.filters.len() >= MAX_FILTERS {
            return Err(Error::new(ERR_EXCEEDED_LIMIT));
        }
        if filter_type == FLOW_CONTROL_FILTER && flow_control.is_none() {
            return Err(Error::new(ERR_NULL_PARAMETER));
        }
        let len = [mask, pattern, flow_control]
            .iter()
            .flatten()
            .map(|m| m.data.len())
            .max()
            .unwrap_or(0);
        if len == 0 || len > MAX_MSG {
            return Err(Error::new(ERR_INVALID_MSG));
        }
        let id = self.new_id();
        let mut p = Self::cmd_proto(CMD_STARTMSGFILTER, proto);
        p.extend_from_slice(&id.to_le_bytes());
        p.extend_from_slice(&filter_type.to_le_bytes());
        // Three slots of `len` bytes each: mask, pattern, flow control.
        for m in [mask, pattern, flow_control] {
            let mut slot = vec![0u8; len];
            if let Some(m) = m {
                slot[..m.data.len()].copy_from_slice(&m.data);
            }
            p.extend_from_slice(&slot);
        }
        self.status_cmd(&p)?;
        self.filters.push((id, proto));
        Ok(id)
    }

    fn stop_msg_filter(&mut self, channel_id: u32, filter_id: u32) -> Result<()> {
        let proto = self.proto_of(channel_id)?;
        match self.filters.iter().find(|(f, _)| *f == filter_id) {
            None => return Err(Error::new(ERR_INVALID_FILTER_ID)),
            Some((_, p)) if *p != proto => return Err(Error::new(ERR_INVALID_CHANNEL_ID)),
            _ => {}
        }
        let mut p = Self::cmd_proto(CMD_STOPMSGFILTER, proto);
        p.extend_from_slice(&filter_id.to_le_bytes());
        self.status_cmd(&p)?;
        self.filters.retain(|(f, _)| *f != filter_id);
        Ok(())
    }

    fn set_programming_voltage(&mut self, device_id: u32, pin: u32, voltage: u32) -> Result<()> {
        self.check_device(device_id)?;
        let mut p = vec![CMD_SETPROGRAMMINGVOLTAGE];
        p.extend_from_slice(&pin.to_le_bytes());
        p.extend_from_slice(&voltage.to_le_bytes());
        self.status_cmd(&p)
    }

    fn read_version(&mut self, device_id: u32) -> Result<Version> {
        self.check_device(device_id)?;
        let r = self.exchange(&[CMD_READVERSION], true, true)?;
        if r.len() > 1 {
            let fw = &r[1..r.len().min(80)];
            let end = fw.iter().position(|&b| b == 0).unwrap_or(fw.len());
            self.firmware = String::from_utf8_lossy(&fw[..end]).into_owned();
        }
        Ok(Version { firmware: self.firmware.clone(), dll: DLL_VERSION.into(), api: "04.04".into() })
    }

    fn ioctl(&mut self, handle_id: u32, ioctl_id: u32, input: IoctlIn) -> Result<IoctlOut> {
        self.check_open()?;
        match ioctl_id {
            READ_VBATT | READ_PROG_VOLTAGE => {
                self.check_device(handle_id)?;
                let r = self.exchange(&[CMD_IOCTL, ioctl_id as u8], true, true)?;
                if r.len() == 5 {
                    Ok(IoctlOut::U32(le32(&r[1..5])))
                } else {
                    status_of(&r).and(Err(Error::failed("bad voltage reply")))
                }
            }
            GET_CONFIG | SET_CONFIG => {
                let proto = self.proto_of(handle_id)?;
                let IoctlIn::Config(params) = input else {
                    return Err(Error::new(ERR_NULL_PARAMETER));
                };
                let mut out = Vec::with_capacity(params.len());
                // One device request per parameter.
                for (param, value) in params {
                    let mut p = Self::ioctl_hdr(ioctl_id, proto);
                    p.extend_from_slice(&param.to_le_bytes());
                    if ioctl_id == SET_CONFIG {
                        p.extend_from_slice(&value.to_le_bytes());
                        self.status_cmd(&p)?;
                    } else {
                        let r = self.exchange(&p, true, true)?;
                        if r.len() == 5 {
                            out.push((param, le32(&r[1..5])));
                        } else {
                            status_of(&r)?;
                            return Err(Error::failed("bad GET_CONFIG reply"));
                        }
                    }
                }
                Ok(if ioctl_id == GET_CONFIG { IoctlOut::Config(out) } else { IoctlOut::None })
            }
            CLEAR_TX_BUFFER | CLEAR_RX_BUFFER | CLEAR_PERIODIC_MSGS | CLEAR_MSG_FILTERS
            | CLEAR_FUNCT_MSG_LOOKUP_TABLE => {
                let proto = self.proto_of(handle_id)?;
                self.status_cmd(&Self::ioctl_hdr(ioctl_id, proto))?;
                match ioctl_id {
                    CLEAR_PERIODIC_MSGS => self.periodic.retain(|(_, p)| *p != proto),
                    CLEAR_MSG_FILTERS => self.filters.retain(|(_, p)| *p != proto),
                    _ => {}
                }
                Ok(IoctlOut::None)
            }
            FIVE_BAUD_INIT | FAST_INIT => {
                let proto = self.proto_of(handle_id)?;
                let data = match (ioctl_id, input) {
                    (FIVE_BAUD_INIT, IoctlIn::Bytes(b)) => b,
                    (FAST_INIT, IoctlIn::Msg(m)) => {
                        if m.protocol_id != proto {
                            return Err(Error::new(ERR_MSG_PROTOCOL_ID));
                        }
                        m.data
                    }
                    _ => return Err(Error::new(ERR_NULL_PARAMETER)),
                };
                if data.len() > MAX_MSG {
                    return Err(Error::new(ERR_INVALID_MSG));
                }
                let mut p = Self::ioctl_hdr(ioctl_id, proto);
                p.extend_from_slice(&data);
                let r = self.exchange(&p, true, true)?;
                if r.len() > 2 {
                    let d = r[1..].to_vec();
                    Ok(if ioctl_id == FIVE_BAUD_INIT {
                        IoctlOut::Bytes(d)
                    } else {
                        IoctlOut::Msg(Msg {
                            protocol_id: proto,
                            timestamp: timestamp_us(),
                            extra_data_index: d.len() as u32,
                            data: d,
                            ..Default::default()
                        })
                    })
                } else {
                    status_of(&r).and(Err(Error::failed("bad init reply")))
                }
            }
            ADD_TO_FUNCT_MSG_LOOKUP_TABLE | DELETE_FROM_FUNCT_MSG_LOOKUP_TABLE => {
                let proto = self.proto_of(handle_id)?;
                let IoctlIn::Bytes(b) = input else {
                    return Err(Error::new(ERR_NULL_PARAMETER));
                };
                if b.is_empty() || b.len() > MAX_MSG {
                    return Err(Error::new(ERR_INVALID_IOCTL_VALUE));
                }
                let mut p = Self::ioctl_hdr(ioctl_id, proto);
                p.extend_from_slice(&b);
                self.status_cmd(&p)?;
                Ok(IoctlOut::None)
            }
            _ => Err(Error::new(ERR_INVALID_IOCTL_ID)),
        }
    }
}
