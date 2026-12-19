//! Wire protocol. Every frame is `u32 LE length` + bincode(`Request`|`Response`).
//! Strict request/response, one outstanding request per connection.
use j2534_api::{Error, IoctlIn, IoctlOut, Msg, Version};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const MAGIC: [u8; 4] = *b"J2NT";
pub const PROTO_VERSION: u16 = 1;
pub const DEFAULT_PORT: u16 = 30534;
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Request {
    Hello { magic: [u8; 4], version: u16, token: String, client: String },
    Ping,
    Open { name: Option<String> },
    Close { device_id: u32 },
    Connect { device_id: u32, protocol_id: u32, flags: u32, baud_rate: u32 },
    Disconnect { channel_id: u32 },
    ReadMsgs { channel_id: u32, max: u32, timeout_ms: u32 },
    WriteMsgs { channel_id: u32, msgs: Vec<Msg>, timeout_ms: u32 },
    StartPeriodicMsg { channel_id: u32, msg: Msg, interval_ms: u32 },
    StopPeriodicMsg { channel_id: u32, msg_id: u32 },
    StartMsgFilter { channel_id: u32, filter_type: u32, mask: Option<Msg>, pattern: Option<Msg>, flow_control: Option<Msg> },
    StopMsgFilter { channel_id: u32, filter_id: u32 },
    SetProgrammingVoltage { device_id: u32, pin: u32, voltage: u32 },
    ReadVersion { device_id: u32 },
    Ioctl { handle_id: u32, ioctl_id: u32, input: IoctlIn },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Response {
    Hello { server: String, backend: String, version: u16 },
    Pong,
    Unit,
    U32(u32),
    Msgs(Vec<Msg>),
    Version(Version),
    Ioctl(IoctlOut),
    Err(Error),
}

pub fn write_frame<W: Write, T: Serialize>(w: &mut W, v: &T) -> io::Result<()> {
    let body = bincode::serialize(v).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut buf = Vec::with_capacity(body.len() + 4);
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf)?;
    w.flush()
}

pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("frame too large: {len}")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    bincode::deserialize(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}
