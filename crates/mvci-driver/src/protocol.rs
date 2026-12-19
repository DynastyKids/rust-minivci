//! MINI-VCI framing, as reverse engineered in falcon35180/MVCI-J2534 (mvci32.c).
//!
//! Request / response packet on the wire:
//!
//! ```text
//!  0      2          4                   4+n        ...       L-1
//! +------+----------+-------------------+----------------+-----+
//! | L LE | n LE     | payload (n bytes) | zero pad       | XOR |
//! +------+----------+-------------------+----------------+-----+
//!        \______________ DES-ECB encrypted ____________/
//!                    (padded to a multiple of 8)
//! ```
//!
//! * `L`   total packet length including itself and the checksum
//! * `n`   payload length
//! * XOR   checksum over every preceding byte (after encryption)
//! * the 8-byte DES key is handed out by the device in reply to the
//!   unencrypted `OPEN_ENC "MVCI-T"` command.
use des::cipher::generic_array::GenericArray;
use des::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use des::Des;

pub const CMD_OPEN_ENC: u8 = 0x01;
pub const CMD_CLOSE_ENC: u8 = 0x02;
pub const CMD_READVERSION: u8 = 0x03;
pub const CMD_CONNECT: u8 = 0x07;
pub const CMD_DISCONNECT: u8 = 0x08;
pub const CMD_READMSG: u8 = 0x09;
pub const CMD_WRITEMSG: u8 = 0x0A;
pub const CMD_STARTMSGFILTER: u8 = 0x0B;
pub const CMD_STOPMSGFILTER: u8 = 0x0C;
pub const CMD_SETPROGRAMMINGVOLTAGE: u8 = 0x0D;
pub const CMD_IOCTL: u8 = 0x0E;
pub const CMD_STARTPERIODICMSG: u8 = 0x0F;
pub const CMD_STOPPERIODICMSG: u8 = 0x10;

/// Name sent with OPEN_ENC.
pub const OPEN_NAME: &[u8] = b"MVCI-T";
/// Wake / reset packet sent right after opening the port (len=3, xor=3).
pub const RESET_PACKET: [u8; 3] = [0x03, 0x00, 0x03];

/// Session cipher (DES-ECB with the device-supplied key).
#[derive(Clone)]
pub struct Cipher(Des);

impl Cipher {
    pub fn new(key: &[u8; 8]) -> Self {
        Cipher(Des::new(GenericArray::from_slice(key)))
    }

    /// Same semantics as `DES_crypt` in the C driver: whole 8-byte blocks in
    /// place; a trailing partial block is zero padded, processed, and only
    /// the first `rem` bytes of the result are kept.
    pub fn crypt(&self, buf: &mut [u8], encrypt: bool) {
        let mut chunks = buf.chunks_mut(8);
        for chunk in &mut chunks {
            let mut block = [0u8; 8];
            block[..chunk.len()].copy_from_slice(chunk);
            let b = GenericArray::from_mut_slice(&mut block);
            if encrypt {
                self.0.encrypt_block(b);
            } else {
                self.0.decrypt_block(b);
            }
            let n = chunk.len();
            chunk.copy_from_slice(&block[..n]);
        }
    }
}

pub fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |a, b| a ^ b)
}

/// Build a wire packet around `payload`.
pub fn encode(payload: &[u8], cipher: Option<&Cipher>) -> Vec<u8> {
    let n = payload.len();
    let mut data_len = n + 2;
    if cipher.is_some() {
        data_len = (data_len + 7) & !7;
    }
    let total = data_len + 3;
    let mut p = vec![0u8; total];
    p[0..2].copy_from_slice(&(total as u16).to_le_bytes());
    p[2..4].copy_from_slice(&(n as u16).to_le_bytes());
    p[4..4 + n].copy_from_slice(payload);
    if let Some(c) = cipher {
        c.crypt(&mut p[2..2 + data_len], true);
    }
    p[total - 1] = xor(&p[..total - 1]);
    p
}

/// Decode the body of a packet (everything after the 2 length bytes).
/// Returns the payload and whether the checksum matched.
pub fn decode_body(len_hdr: [u8; 2], mut body: Vec<u8>, cipher: Option<&Cipher>) -> Result<(Vec<u8>, bool), String> {
    if body.len() < 3 {
        return Err(format!("short packet ({} bytes)", body.len()));
    }
    let checksum_ok = {
        let x = xor(&len_hdr) ^ xor(&body[..body.len() - 1]);
        x == body[body.len() - 1]
    };
    let enc_len = body.len() - 1;
    if let Some(c) = cipher {
        c.crypt(&mut body[..enc_len], false);
    }
    let n = u16::from_le_bytes([body[0], body[1]]) as usize;
    let n = n.min(body.len() - 3);
    Ok((body[2..2 + n].to_vec(), checksum_ok))
}

pub fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn des_known_vector() {
        // FIPS 81 / classic DES test vector
        let c = Cipher::new(&[0x13, 0x34, 0x57, 0x79, 0x9B, 0xBC, 0xDF, 0xF1]);
        let mut b = [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF];
        c.crypt(&mut b, true);
        assert_eq!(b, [0x85, 0xE8, 0x13, 0x54, 0x0F, 0x0A, 0xB4, 0x05]);
        c.crypt(&mut b, false);
        assert_eq!(b, [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF]);
    }

    #[test]
    fn plain_open_packet_matches_c_driver() {
        // sendRequest({0x01,'M','V','C','I','-','T'}, 7, FALSE)
        let mut payload = vec![CMD_OPEN_ENC];
        payload.extend_from_slice(OPEN_NAME);
        let p = encode(&payload, None);
        assert_eq!(p.len(), 7 + 2 + 3);
        assert_eq!(&p[..4], &[12, 0, 7, 0]);
        assert_eq!(&p[4..11], &payload[..]);
        assert_eq!(p[11], xor(&p[..11]));
    }

    #[test]
    fn encrypted_roundtrip() {
        let c = Cipher::new(b"8bytekey");
        let payload = [CMD_CONNECT, 6, 0, 0, 0, 0, 0, 0, 0, 0x20, 0xA1, 0x07, 0x00];
        let p = encode(&payload, Some(&c));
        assert_eq!((p.len() - 3) % 8, 0);
        let (out, ok) = decode_body([p[0], p[1]], p[2..].to_vec(), Some(&c)).unwrap();
        assert!(ok);
        assert_eq!(out, payload);
    }
}
