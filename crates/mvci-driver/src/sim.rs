//! Software model of the MINI-VCI firmware side of the protocol.
//!
//! It is *not* a CAN stack: written frames are looped back to the reader.
//! Its purpose is to exercise the framing, encryption and command layout of
//! [`crate::Mvci`] end to end (unit tests, `mode = "mvci-sim"` demos).
use crate::protocol::*;
use j2534_api::{STATUS_NOERROR, ERR_BUFFER_EMPTY, ERR_INVALID_PROTOCOL_ID};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use vci_link::{mem, Link};

pub const SIM_KEY: [u8; 8] = [0x4D, 0x56, 0x43, 0x49, 0x2D, 0x52, 0x53, 0x21];

/// Spawn a simulated device; returns the host side link.
pub fn spawn() -> Box<dyn Link> {
    let (host, mut dev) = mem::pair();
    std::thread::spawn(move || {
        let _ = run(&mut dev);
    });
    Box::new(host)
}

fn run(dev: &mut dyn Link) -> std::io::Result<()> {
    let mut cipher: Option<Cipher> = None;
    let mut queues: HashMap<u32, VecDeque<(u32, Vec<u8>)>> = HashMap::new();
    let mut config: HashMap<(u32, u32), u32> = HashMap::new();
    loop {
        let mut hdr = [0u8; 2];
        match dev.read_exact_timeout(&mut hdr, Duration::from_secs(3600)) {
            Ok(()) => {}
            Err(_) => return Ok(()),
        }
        let total = u16::from_le_bytes(hdr) as usize;
        let mut body = vec![0u8; total.saturating_sub(2)];
        dev.read_exact_timeout(&mut body, Duration::from_secs(5))?;
        if total <= 3 {
            continue; // RESET_PACKET
        }
        // Requests after the handshake are encrypted.
        let Ok((req, _)) = decode_body(hdr, body, cipher.as_ref()) else { continue };
        let le = |o: usize| le32(&req[o..o + 4]);
        let st = |code: i32| vec![req[0], code as u8];
        let (resp, encrypt_resp) = match req[0] {
            CMD_OPEN_ENC => {
                let mut r = vec![1u8];
                r.extend_from_slice(&SIM_KEY);
                let out = encode(&r, None);
                dev.write_all(&out)?;
                cipher = Some(Cipher::new(&SIM_KEY));
                continue;
            }
            CMD_CLOSE_ENC => (st(STATUS_NOERROR), false),
            CMD_READVERSION => {
                let mut r = vec![CMD_READVERSION];
                r.extend_from_slice(b"MVCI-SIM 1.0");
                (r, true)
            }
            CMD_CONNECT => {
                let proto = le(1);
                if proto == 0 || proto > 10 {
                    (st(ERR_INVALID_PROTOCOL_ID), true)
                } else {
                    queues.insert(proto, VecDeque::new());
                    (st(STATUS_NOERROR), true)
                }
            }
            CMD_DISCONNECT => {
                queues.remove(&le(1));
                (st(STATUS_NOERROR), true)
            }
            CMD_WRITEMSG => {
                let proto = le(1);
                let data = req[9..].to_vec();
                queues.entry(proto).or_default().push_back((1, data)); // TX echo
                (st(STATUS_NOERROR), true)
            }
            CMD_READMSG => match queues.get_mut(&le(1)).and_then(|q| q.pop_front()) {
                Some((rx, data)) => {
                    let mut r = vec![CMD_READMSG];
                    r.extend_from_slice(&rx.to_le_bytes());
                    r.extend_from_slice(&(data.len() as u32).to_le_bytes());
                    r.extend_from_slice(&data);
                    (r, true)
                }
                None => (st(ERR_BUFFER_EMPTY), true),
            },
            CMD_IOCTL => {
                let id = req[1] as u32;
                match id {
                    0x03 | 0x0E => {
                        let mut r = vec![CMD_IOCTL];
                        r.extend_from_slice(&12_345u32.to_le_bytes());
                        (r, true)
                    }
                    0x01 => {
                        let v = config.get(&(le(2), le(6))).copied().unwrap_or(0);
                        let mut r = vec![CMD_IOCTL];
                        r.extend_from_slice(&v.to_le_bytes());
                        (r, true)
                    }
                    0x02 => {
                        config.insert((le(2), le(6)), le(10));
                        (st(STATUS_NOERROR), true)
                    }
                    0x04 => (vec![CMD_IOCTL, 0x08, 0x08], true),
                    0x05 => {
                        let mut r = vec![CMD_IOCTL];
                        r.extend_from_slice(&[0xC1, 0xEF, 0x8F]);
                        (r, true)
                    }
                    _ => (st(STATUS_NOERROR), true),
                }
            }
            _ => (st(STATUS_NOERROR), true),
        };
        let c = if encrypt_resp { cipher.as_ref() } else { None };
        dev.write_all(&encode(&resp, c))?;
    }
}
