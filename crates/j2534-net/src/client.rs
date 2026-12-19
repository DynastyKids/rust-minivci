//! `PassThru` backend that forwards every call to a remote `mvci-server`.
use crate::proto::*;
use j2534_api::*;
use log::{info, warn};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct RemoteConfig {
    pub host: String,
    pub port: u16,
    pub token: String,
    pub connect_timeout: Duration,
    /// Extra time allowed on top of each call's own J2534 timeout.
    pub io_margin: Duration,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_PORT,
            token: String::new(),
            connect_timeout: Duration::from_secs(5),
            io_margin: Duration::from_secs(10),
        }
    }
}

pub struct Remote {
    cfg: RemoteConfig,
    sock: Option<TcpStream>,
    server: String,
}

/// Result of [`Remote::probe`].
#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub server: String,
    pub backend: String,
    pub rtt: Duration,
}

impl Remote {
    pub fn new(cfg: RemoteConfig) -> Self {
        Self { cfg, sock: None, server: String::new() }
    }

    /// Connect + handshake + ping, without opening the device.
    pub fn probe(cfg: &RemoteConfig) -> Result<ProbeResult> {
        let mut r = Remote::new(cfg.clone());
        let (server, backend) = r.ensure_connected()?;
        let t = Instant::now();
        match r.call(Request::Ping, 0)? {
            Response::Pong => {}
            other => return Err(Error::failed(format!("unexpected {other:?}"))),
        }
        Ok(ProbeResult { server, backend, rtt: t.elapsed() })
    }

    fn ensure_connected(&mut self) -> Result<(String, String)> {
        if self.sock.is_some() {
            return Ok((self.server.clone(), String::new()));
        }
        let addr = (self.cfg.host.as_str(), self.cfg.port)
            .to_socket_addrs()
            .map_err(|e| Error::not_connected(format!("resolve {}: {e}", self.cfg.host)))?
            .next()
            .ok_or_else(|| Error::not_connected("no address"))?;
        let s = TcpStream::connect_timeout(&addr, self.cfg.connect_timeout)
            .map_err(|e| Error::not_connected(format!("connect {addr}: {e}")))?;
        s.set_nodelay(true).ok();
        self.sock = Some(s);
        let hello = Request::Hello {
            magic: MAGIC,
            version: PROTO_VERSION,
            token: self.cfg.token.clone(),
            client: format!("mvci-j2534/{} pid {}", env!("CARGO_PKG_VERSION"), std::process::id()),
        };
        match self.call(hello, 0) {
            Ok(Response::Hello { server, backend, .. }) => {
                info!("connected to {server} ({backend}) at {addr}");
                self.server = server.clone();
                Ok((server, backend))
            }
            Ok(Response::Err(e)) | Err(e) => {
                self.sock = None;
                Err(e)
            }
            Ok(other) => {
                self.sock = None;
                Err(Error::failed(format!("bad handshake {other:?}")))
            }
        }
    }

    fn call(&mut self, req: Request, timeout_ms: u32) -> Result<Response> {
        let sock = self.sock.as_mut().ok_or_else(|| Error::new(ERR_DEVICE_NOT_CONNECTED))?;
        let to = Duration::from_millis(timeout_ms as u64) + self.cfg.io_margin;
        sock.set_read_timeout(Some(to)).ok();
        sock.set_write_timeout(Some(self.cfg.io_margin)).ok();
        let r = write_frame(sock, &req).and_then(|_| read_frame::<_, Response>(sock));
        match r {
            Ok(Response::Err(e)) => Err(e),
            Ok(resp) => Ok(resp),
            Err(e) => {
                warn!("link to {} lost: {e}", self.cfg.host);
                self.sock = None;
                Err(Error::not_connected(format!("remote link lost: {e}")))
            }
        }
    }

    fn unit(&mut self, req: Request) -> Result<()> {
        match self.call(req, 0)? {
            Response::Unit => Ok(()),
            o => Err(Error::failed(format!("unexpected {o:?}"))),
        }
    }
    fn u32(&mut self, req: Request, timeout_ms: u32) -> Result<u32> {
        match self.call(req, timeout_ms)? {
            Response::U32(v) => Ok(v),
            o => Err(Error::failed(format!("unexpected {o:?}"))),
        }
    }
}

impl PassThru for Remote {
    fn backend_name(&self) -> String {
        format!("tcp:{}:{}", self.cfg.host, self.cfg.port)
    }
    fn open(&mut self, name: Option<&str>) -> Result<u32> {
        self.ensure_connected()?;
        self.u32(Request::Open { name: name.map(str::to_string) }, 0)
    }
    fn close(&mut self, device_id: u32) -> Result<()> {
        let r = self.unit(Request::Close { device_id });
        self.sock = None;
        r
    }
    fn connect(&mut self, device_id: u32, protocol_id: u32, flags: u32, baud_rate: u32) -> Result<u32> {
        self.u32(Request::Connect { device_id, protocol_id, flags, baud_rate }, 0)
    }
    fn disconnect(&mut self, channel_id: u32) -> Result<()> {
        self.unit(Request::Disconnect { channel_id })
    }
    fn read_msgs(&mut self, channel_id: u32, max: u32, timeout_ms: u32) -> Result<Vec<Msg>> {
        match self.call(Request::ReadMsgs { channel_id, max, timeout_ms }, timeout_ms)? {
            Response::Msgs(v) => Ok(v),
            o => Err(Error::failed(format!("unexpected {o:?}"))),
        }
    }
    fn write_msgs(&mut self, channel_id: u32, msgs: &[Msg], timeout_ms: u32) -> Result<u32> {
        self.u32(Request::WriteMsgs { channel_id, msgs: msgs.to_vec(), timeout_ms }, timeout_ms)
    }
    fn start_periodic_msg(&mut self, channel_id: u32, msg: &Msg, interval_ms: u32) -> Result<u32> {
        self.u32(Request::StartPeriodicMsg { channel_id, msg: msg.clone(), interval_ms }, 0)
    }
    fn stop_periodic_msg(&mut self, channel_id: u32, msg_id: u32) -> Result<()> {
        self.unit(Request::StopPeriodicMsg { channel_id, msg_id })
    }
    fn start_msg_filter(&mut self, channel_id: u32, filter_type: u32, m: Option<&Msg>, p: Option<&Msg>, f: Option<&Msg>) -> Result<u32> {
        self.u32(
            Request::StartMsgFilter {
                channel_id,
                filter_type,
                mask: m.cloned(),
                pattern: p.cloned(),
                flow_control: f.cloned(),
            },
            0,
        )
    }
    fn stop_msg_filter(&mut self, channel_id: u32, filter_id: u32) -> Result<()> {
        self.unit(Request::StopMsgFilter { channel_id, filter_id })
    }
    fn set_programming_voltage(&mut self, device_id: u32, pin: u32, voltage: u32) -> Result<()> {
        self.unit(Request::SetProgrammingVoltage { device_id, pin, voltage })
    }
    fn read_version(&mut self, device_id: u32) -> Result<Version> {
        match self.call(Request::ReadVersion { device_id }, 0)? {
            Response::Version(mut v) => {
                v.dll = format!("{} (remote via {})", v.dll, self.cfg.host);
                Ok(v)
            }
            o => Err(Error::failed(format!("unexpected {o:?}"))),
        }
    }
    fn ioctl(&mut self, handle_id: u32, ioctl_id: u32, input: IoctlIn) -> Result<IoctlOut> {
        // FAST_INIT / FIVE_BAUD_INIT can take a few seconds on K-line.
        let t = if matches!(ioctl_id, FIVE_BAUD_INIT | FAST_INIT) { 10_000 } else { 0 };
        match self.call(Request::Ioctl { handle_id, ioctl_id, input }, t)? {
            Response::Ioctl(o) => Ok(o),
            o => Err(Error::failed(format!("unexpected {o:?}"))),
        }
    }
}
