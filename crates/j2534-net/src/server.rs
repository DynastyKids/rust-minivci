//! Shares a local `PassThru` backend (normally the MINI-VCI on USB) over TCP.
use crate::cidr::Cidr;
use crate::proto::*;
use j2534_api::*;
use log::{info, warn};
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type Factory = Arc<dyn Fn() -> Result<Box<dyn PassThru>> + Send + Sync>;

#[derive(Clone)]
pub struct ServerOptions {
    pub name: String,
    pub token: String,
    /// Allowed client networks. Empty = allow all.
    pub allow: Vec<Cidr>,
    pub factory: Factory,
    /// Drop idle connections after this long (no request at all).
    pub idle_timeout: Duration,
}

/// Events for UIs / logs.
#[derive(Debug, Clone)]
pub enum ServerEvent {
    Listening(SocketAddr),
    Rejected(SocketAddr, String),
    ClientConnected(SocketAddr, String),
    DeviceOpened(SocketAddr),
    ClientGone(SocketAddr),
    Error(String),
}

pub type EventSink = Arc<dyn Fn(ServerEvent) + Send + Sync>;

/// Handle to stop a running server.
#[derive(Clone, Default)]
pub struct StopHandle(Arc<AtomicBool>);
impl StopHandle {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Run the accept loop until `stop` is triggered. Blocks the calling thread.
pub fn serve(listener: TcpListener, opts: ServerOptions, events: EventSink, stop: StopHandle) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    if let Ok(a) = listener.local_addr() {
        events(ServerEvent::Listening(a));
    }
    let busy: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    while !stop.stopped() {
        match listener.accept() {
            Ok((s, peer)) => {
                if !opts.allow.is_empty() && !opts.allow.iter().any(|c| c.contains(peer.ip())) {
                    events(ServerEvent::Rejected(peer, "address not in allow list".into()));
                    continue;
                }
                let (o, e, b, st) = (opts.clone(), events.clone(), busy.clone(), stop.clone());
                std::thread::spawn(move || {
                    if let Err(err) = session(s, peer, &o, &e, &b, &st) {
                        if err.kind() != io::ErrorKind::UnexpectedEof {
                            e(ServerEvent::Error(format!("{peer}: {err}")));
                        }
                    }
                    let mut g = b.lock().unwrap();
                    if *g == Some(peer) {
                        *g = None;
                    }
                    e(ServerEvent::ClientGone(peer));
                });
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                events(ServerEvent::Error(format!("accept: {e}")));
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    Ok(())
}

fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn session(
    mut s: TcpStream,
    peer: SocketAddr,
    opts: &ServerOptions,
    events: &EventSink,
    busy: &Arc<Mutex<Option<SocketAddr>>>,
    stop: &StopHandle,
) -> io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    // Handshake
    match read_frame::<_, Request>(&mut s)? {
        Request::Hello { magic, version, token, client } => {
            if magic != MAGIC || version != PROTO_VERSION {
                write_frame(&mut s, &Response::Err(Error::failed("protocol version mismatch")))?;
                events(ServerEvent::Rejected(peer, "version mismatch".into()));
                return Ok(());
            }
            if !opts.token.is_empty() && !ct_eq(&token, &opts.token) {
                write_frame(&mut s, &Response::Err(Error::failed("bad access token")))?;
                events(ServerEvent::Rejected(peer, "bad token".into()));
                return Ok(());
            }
            events(ServerEvent::ClientConnected(peer, client));
        }
        _ => return Ok(()),
    }
    let backend_desc = "j2534".to_string();
    write_frame(
        &mut s,
        &Response::Hello { server: opts.name.clone(), backend: backend_desc, version: PROTO_VERSION },
    )?;
    s.set_read_timeout(Some(opts.idle_timeout))?;

    let mut dev: Option<Box<dyn PassThru>> = None;
    loop {
        if stop.stopped() {
            return Ok(());
        }
        let req: Request = read_frame(&mut s)?;
        let resp = match req {
            Request::Hello { .. } => Response::Err(Error::failed("already greeted")),
            Request::Ping => Response::Pong,
            Request::Open { name } => {
                let mut g = busy.lock().unwrap();
                if g.is_some() && *g != Some(peer) {
                    Response::Err(Error::with(ERR_DEVICE_IN_USE, format!("device in use by {}", g.unwrap())))
                } else if dev.is_some() {
                    Response::Err(Error::new(ERR_DEVICE_IN_USE))
                } else {
                    match (opts.factory)().and_then(|mut d| d.open(name.as_deref()).map(|id| (d, id))) {
                        Ok((d, id)) => {
                            info!("{peer} opened {}", d.backend_name());
                            dev = Some(d);
                            *g = Some(peer);
                            events(ServerEvent::DeviceOpened(peer));
                            Response::U32(id)
                        }
                        Err(e) => Response::Err(e),
                    }
                }
            }
            req => match dev.as_mut() {
                None => Response::Err(Error::new(ERR_DEVICE_NOT_CONNECTED)),
                Some(d) => {
                    let close = matches!(req, Request::Close { .. });
                    let r = dispatch(d.as_mut(), req);
                    if close && matches!(r, Response::Unit) {
                        dev = None;
                        *busy.lock().unwrap() = None;
                    }
                    r
                }
            },
        };
        if let Err(e) = write_frame(&mut s, &resp) {
            warn!("{peer}: write failed: {e}");
            return Err(e);
        }
    }
}

fn wrap<T>(r: Result<T>, f: impl FnOnce(T) -> Response) -> Response {
    match r {
        Ok(v) => f(v),
        Err(e) => Response::Err(e),
    }
}

/// Execute one request against a backend.
pub fn dispatch(d: &mut dyn PassThru, req: Request) -> Response {
    use Request as R;
    match req {
        R::Close { device_id } => wrap(d.close(device_id), |_| Response::Unit),
        R::Connect { device_id, protocol_id, flags, baud_rate } => {
            wrap(d.connect(device_id, protocol_id, flags, baud_rate), Response::U32)
        }
        R::Disconnect { channel_id } => wrap(d.disconnect(channel_id), |_| Response::Unit),
        R::ReadMsgs { channel_id, max, timeout_ms } => {
            wrap(d.read_msgs(channel_id, max.min(512), timeout_ms.min(60_000)), Response::Msgs)
        }
        R::WriteMsgs { channel_id, msgs, timeout_ms } => wrap(d.write_msgs(channel_id, &msgs, timeout_ms), Response::U32),
        R::StartPeriodicMsg { channel_id, msg, interval_ms } => {
            wrap(d.start_periodic_msg(channel_id, &msg, interval_ms), Response::U32)
        }
        R::StopPeriodicMsg { channel_id, msg_id } => wrap(d.stop_periodic_msg(channel_id, msg_id), |_| Response::Unit),
        R::StartMsgFilter { channel_id, filter_type, mask, pattern, flow_control } => wrap(
            d.start_msg_filter(channel_id, filter_type, mask.as_ref(), pattern.as_ref(), flow_control.as_ref()),
            Response::U32,
        ),
        R::StopMsgFilter { channel_id, filter_id } => wrap(d.stop_msg_filter(channel_id, filter_id), |_| Response::Unit),
        R::SetProgrammingVoltage { device_id, pin, voltage } => {
            wrap(d.set_programming_voltage(device_id, pin, voltage), |_| Response::Unit)
        }
        R::ReadVersion { device_id } => wrap(d.read_version(device_id), Response::Version),
        R::Ioctl { handle_id, ioctl_id, input } => wrap(d.ioctl(handle_id, ioctl_id, input), Response::Ioctl),
        R::Hello { .. } | R::Ping | R::Open { .. } => Response::Err(Error::new(ERR_FAILED)),
    }
}
