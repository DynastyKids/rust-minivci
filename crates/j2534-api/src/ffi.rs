//! C ABI structures of SAE J2534-1 v04.04.
//!
//! All integer fields are 32-bit on every platform (the spec's `unsigned long`
//! on Win32). This matches what every known non-Windows consumer expects.
#![allow(non_snake_case, non_camel_case_types)]

pub const PASSTHRU_MSG_DATA_SIZE: usize = 4128;

#[repr(C)]
#[derive(Clone)]
pub struct PASSTHRU_MSG {
    pub ProtocolID: u32,
    pub RxStatus: u32,
    pub TxFlags: u32,
    pub Timestamp: u32,
    pub DataSize: u32,
    pub ExtraDataIndex: u32,
    pub Data: [u8; PASSTHRU_MSG_DATA_SIZE],
}

impl Default for PASSTHRU_MSG {
    fn default() -> Self {
        Self {
            ProtocolID: 0,
            RxStatus: 0,
            TxFlags: 0,
            Timestamp: 0,
            DataSize: 0,
            ExtraDataIndex: 0,
            Data: [0; PASSTHRU_MSG_DATA_SIZE],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SCONFIG {
    pub Parameter: u32,
    pub Value: u32,
}

#[repr(C)]
#[derive(Debug)]
pub struct SCONFIG_LIST {
    pub NumOfParams: u32,
    pub ConfigPtr: *mut SCONFIG,
}

#[repr(C)]
#[derive(Debug)]
pub struct SBYTE_ARRAY {
    pub NumOfBytes: u32,
    pub BytePtr: *mut u8,
}

impl crate::Msg {
    /// Copy out of a C message. `p` must be a valid pointer.
    ///
    /// # Safety
    /// `p` must point to a readable `PASSTHRU_MSG`.
    pub unsafe fn from_ffi(p: *const PASSTHRU_MSG) -> Self {
        let c = &*p;
        let n = (c.DataSize as usize).min(PASSTHRU_MSG_DATA_SIZE);
        Self {
            protocol_id: c.ProtocolID,
            rx_status: c.RxStatus,
            tx_flags: c.TxFlags,
            timestamp: c.Timestamp,
            extra_data_index: c.ExtraDataIndex,
            data: c.Data[..n].to_vec(),
        }
    }

    /// Write into a C message.
    ///
    /// # Safety
    /// `p` must point to a writable `PASSTHRU_MSG`.
    pub unsafe fn to_ffi(&self, p: *mut PASSTHRU_MSG) {
        let c = &mut *p;
        let n = self.data.len().min(PASSTHRU_MSG_DATA_SIZE);
        c.ProtocolID = self.protocol_id;
        c.RxStatus = self.rx_status;
        c.TxFlags = self.tx_flags;
        c.Timestamp = self.timestamp;
        c.DataSize = n as u32;
        c.ExtraDataIndex = self.extra_data_index.min(n as u32);
        c.Data[..n].copy_from_slice(&self.data[..n]);
    }

    pub fn to_ffi_owned(&self) -> Box<PASSTHRU_MSG> {
        let mut b = Box::<PASSTHRU_MSG>::default();
        unsafe { self.to_ffi(&mut *b) };
        b
    }
}
