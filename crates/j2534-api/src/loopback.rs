//! In-process loopback device: every written message is echoed back on the
//! same channel. Used for testing the DLL, the TCP link and the GUI without
//! hardware.
use crate::*;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Loopback {
    open: bool,
    next_id: u32,
    channels: HashMap<u32, (u32, VecDeque<Msg>)>,
}

impl Loopback {
    pub fn new() -> Self {
        Self { next_id: 1, ..Default::default() }
    }
    fn chan(&mut self, id: u32) -> Result<&mut (u32, VecDeque<Msg>)> {
        self.channels.get_mut(&id).ok_or(Error::new(ERR_INVALID_CHANNEL_ID))
    }
    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
}

impl PassThru for Loopback {
    fn backend_name(&self) -> String {
        "loopback".into()
    }
    fn open(&mut self, _name: Option<&str>) -> Result<u32> {
        if self.open {
            return Err(Error::new(ERR_DEVICE_IN_USE));
        }
        self.open = true;
        Ok(1)
    }
    fn close(&mut self, device_id: u32) -> Result<()> {
        if !self.open || device_id != 1 {
            return Err(Error::new(ERR_INVALID_DEVICE_ID));
        }
        self.open = false;
        self.channels.clear();
        Ok(())
    }
    fn connect(&mut self, device_id: u32, protocol_id: u32, _flags: u32, _baud: u32) -> Result<u32> {
        if !self.open || device_id != 1 {
            return Err(Error::new(ERR_INVALID_DEVICE_ID));
        }
        if self.channels.values().any(|(p, _)| *p == protocol_id) {
            return Err(Error::new(ERR_CHANNEL_IN_USE));
        }
        let id = self.id();
        self.channels.insert(id, (protocol_id, VecDeque::new()));
        Ok(id)
    }
    fn disconnect(&mut self, channel_id: u32) -> Result<()> {
        self.channels.remove(&channel_id).map(|_| ()).ok_or(Error::new(ERR_INVALID_CHANNEL_ID))
    }
    fn read_msgs(&mut self, channel_id: u32, max: u32, timeout_ms: u32) -> Result<Vec<Msg>> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            let (_, q) = self.chan(channel_id)?;
            if !q.is_empty() || Instant::now() >= deadline {
                let n = (max as usize).min(q.len());
                return Ok(q.drain(..n).collect());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn write_msgs(&mut self, channel_id: u32, msgs: &[Msg], _timeout_ms: u32) -> Result<u32> {
        let (proto, q) = self.chan(channel_id)?;
        let proto = *proto;
        for m in msgs {
            if m.protocol_id != proto {
                return Err(Error::new(ERR_MSG_PROTOCOL_ID));
            }
            let mut echo = m.clone();
            echo.rx_status = TX_MSG_TYPE;
            echo.timestamp = timestamp_us();
            echo.extra_data_index = echo.data.len() as u32;
            q.push_back(echo);
        }
        Ok(msgs.len() as u32)
    }
    fn start_periodic_msg(&mut self, channel_id: u32, _msg: &Msg, _interval: u32) -> Result<u32> {
        self.chan(channel_id)?;
        Ok(self.id())
    }
    fn stop_periodic_msg(&mut self, channel_id: u32, _msg_id: u32) -> Result<()> {
        self.chan(channel_id).map(|_| ())
    }
    fn start_msg_filter(&mut self, channel_id: u32, _t: u32, _m: Option<&Msg>, _p: Option<&Msg>, _f: Option<&Msg>) -> Result<u32> {
        self.chan(channel_id)?;
        Ok(self.id())
    }
    fn stop_msg_filter(&mut self, channel_id: u32, _id: u32) -> Result<()> {
        self.chan(channel_id).map(|_| ())
    }
    fn set_programming_voltage(&mut self, _d: u32, _p: u32, _v: u32) -> Result<()> {
        Ok(())
    }
    fn read_version(&mut self, _d: u32) -> Result<Version> {
        Ok(Version {
            firmware: "LOOPBACK".into(),
            dll: concat!("MiniVCI-RS ", env!("CARGO_PKG_VERSION")).into(),
            api: "04.04".into(),
        })
    }
    fn ioctl(&mut self, _h: u32, ioctl_id: u32, input: IoctlIn) -> Result<IoctlOut> {
        match (ioctl_id, input) {
            (READ_VBATT, _) | (READ_PROG_VOLTAGE, _) => Ok(IoctlOut::U32(12_600)),
            (GET_CONFIG, IoctlIn::Config(c)) => Ok(IoctlOut::Config(c)),
            (FIVE_BAUD_INIT, _) => Ok(IoctlOut::Bytes(vec![0x08, 0x08])),
            (FAST_INIT, IoctlIn::Msg(m)) => Ok(IoctlOut::Msg(m)),
            _ => Ok(IoctlOut::None),
        }
    }
}
