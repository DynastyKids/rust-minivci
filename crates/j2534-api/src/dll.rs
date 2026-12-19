//! Passthrough backend: load a third-party J2534 v04.04 DLL / shared object
//! and forward every call to it. Combined with [`crate::trace::Traced`] this
//! is a J2534 logger; combined with the TCP server it shares *any* J2534
//! device over the network.
#![allow(non_snake_case)]
use crate::ffi::*;
use crate::*;
use libloading::Library;
use std::ffi::{c_char, c_void, CStr};

type FnOpen = unsafe extern "system" fn(*const c_void, *mut u32) -> i32;
type FnClose = unsafe extern "system" fn(u32) -> i32;
type FnConnect = unsafe extern "system" fn(u32, u32, u32, u32, *mut u32) -> i32;
type FnDisconnect = unsafe extern "system" fn(u32) -> i32;
type FnReadMsgs = unsafe extern "system" fn(u32, *mut PASSTHRU_MSG, *mut u32, u32) -> i32;
type FnWriteMsgs = unsafe extern "system" fn(u32, *mut PASSTHRU_MSG, *mut u32, u32) -> i32;
type FnStartPeriodic = unsafe extern "system" fn(u32, *const PASSTHRU_MSG, *mut u32, u32) -> i32;
type FnStopPeriodic = unsafe extern "system" fn(u32, u32) -> i32;
type FnStartFilter = unsafe extern "system" fn(
    u32,
    u32,
    *const PASSTHRU_MSG,
    *const PASSTHRU_MSG,
    *const PASSTHRU_MSG,
    *mut u32,
) -> i32;
type FnStopFilter = unsafe extern "system" fn(u32, u32) -> i32;
type FnSetProgV = unsafe extern "system" fn(u32, u32, u32) -> i32;
type FnReadVersion = unsafe extern "system" fn(u32, *mut c_char, *mut c_char, *mut c_char) -> i32;
type FnGetLastError = unsafe extern "system" fn(*mut c_char) -> i32;
type FnIoctl = unsafe extern "system" fn(u32, u32, *mut c_void, *mut c_void) -> i32;

struct Fns {
    open: FnOpen,
    close: FnClose,
    connect: FnConnect,
    disconnect: FnDisconnect,
    read: FnReadMsgs,
    write: FnWriteMsgs,
    start_periodic: FnStartPeriodic,
    stop_periodic: FnStopPeriodic,
    start_filter: FnStartFilter,
    stop_filter: FnStopFilter,
    set_prog_v: FnSetProgV,
    read_version: FnReadVersion,
    get_last_error: FnGetLastError,
    ioctl: FnIoctl,
}

pub struct DllBackend {
    path: String,
    fns: Fns,
    _lib: Library,
}

// The foreign library is only ever called with the outer mutex held.
unsafe impl Send for DllBackend {}

impl DllBackend {
    pub fn load(path: &str) -> Result<Self> {
        unsafe {
            let lib = Library::new(path).map_err(|e| Error::not_connected(format!("load {path}: {e}")))?;
            macro_rules! sym {
                ($n:literal) => {
                    *lib.get(concat!($n, "\0").as_bytes())
                        .map_err(|e| Error::not_connected(format!("{}: {e}", $n)))?
                };
            }
            let fns = Fns {
                open: sym!("PassThruOpen"),
                close: sym!("PassThruClose"),
                connect: sym!("PassThruConnect"),
                disconnect: sym!("PassThruDisconnect"),
                read: sym!("PassThruReadMsgs"),
                write: sym!("PassThruWriteMsgs"),
                start_periodic: sym!("PassThruStartPeriodicMsg"),
                stop_periodic: sym!("PassThruStopPeriodicMsg"),
                start_filter: sym!("PassThruStartMsgFilter"),
                stop_filter: sym!("PassThruStopMsgFilter"),
                set_prog_v: sym!("PassThruSetProgrammingVoltage"),
                read_version: sym!("PassThruReadVersion"),
                get_last_error: sym!("PassThruGetLastError"),
                ioctl: sym!("PassThruIoctl"),
            };
            Ok(Self { path: path.to_string(), fns, _lib: lib })
        }
    }

    fn check(&self, rc: i32) -> Result<()> {
        if rc == STATUS_NOERROR {
            return Ok(());
        }
        let mut buf = [0 as c_char; 256];
        unsafe { (self.fns.get_last_error)(buf.as_mut_ptr()) };
        let s = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
        Err(if s.is_empty() { Error::new(rc) } else { Error::with(rc, s) })
    }
}

fn opt_ptr(b: &Option<Box<PASSTHRU_MSG>>) -> *const PASSTHRU_MSG {
    b.as_ref().map(|b| &**b as *const _).unwrap_or(std::ptr::null())
}

impl PassThru for DllBackend {
    fn backend_name(&self) -> String {
        format!("dll:{}", self.path)
    }
    fn open(&mut self, name: Option<&str>) -> Result<u32> {
        let cname = name.map(|n| std::ffi::CString::new(n).unwrap_or_default());
        let p = cname.as_ref().map(|c| c.as_ptr() as *const c_void).unwrap_or(std::ptr::null());
        let mut id = 0;
        self.check(unsafe { (self.fns.open)(p, &mut id) })?;
        Ok(id)
    }
    fn close(&mut self, device_id: u32) -> Result<()> {
        self.check(unsafe { (self.fns.close)(device_id) })
    }
    fn connect(&mut self, d: u32, p: u32, f: u32, b: u32) -> Result<u32> {
        let mut id = 0;
        self.check(unsafe { (self.fns.connect)(d, p, f, b, &mut id) })?;
        Ok(id)
    }
    fn disconnect(&mut self, c: u32) -> Result<()> {
        self.check(unsafe { (self.fns.disconnect)(c) })
    }
    fn read_msgs(&mut self, c: u32, max: u32, timeout: u32) -> Result<Vec<Msg>> {
        let max = max.clamp(1, 256);
        let mut buf: Vec<PASSTHRU_MSG> = vec![PASSTHRU_MSG::default(); max as usize];
        let mut n = max;
        let rc = unsafe { (self.fns.read)(c, buf.as_mut_ptr(), &mut n, timeout) };
        let n = n.min(max) as usize;
        let msgs: Vec<Msg> = buf[..n].iter().map(|m| unsafe { Msg::from_ffi(m) }).collect();
        match rc {
            STATUS_NOERROR => Ok(msgs),
            ERR_BUFFER_EMPTY | ERR_TIMEOUT if n > 0 => Ok(msgs),
            ERR_BUFFER_EMPTY | ERR_TIMEOUT => Ok(Vec::new()),
            rc => self.check(rc).map(|_| msgs),
        }
    }
    fn write_msgs(&mut self, c: u32, msgs: &[Msg], timeout: u32) -> Result<u32> {
        let mut buf: Vec<PASSTHRU_MSG> = msgs.iter().map(|m| *m.to_ffi_owned()).collect();
        let mut n = buf.len() as u32;
        let rc = unsafe { (self.fns.write)(c, buf.as_mut_ptr(), &mut n, timeout) };
        self.check(rc).map(|_| n)
    }
    fn start_periodic_msg(&mut self, c: u32, m: &Msg, i: u32) -> Result<u32> {
        let b = m.to_ffi_owned();
        let mut id = 0;
        self.check(unsafe { (self.fns.start_periodic)(c, &*b, &mut id, i) })?;
        Ok(id)
    }
    fn stop_periodic_msg(&mut self, c: u32, id: u32) -> Result<()> {
        self.check(unsafe { (self.fns.stop_periodic)(c, id) })
    }
    fn start_msg_filter(&mut self, c: u32, t: u32, m: Option<&Msg>, p: Option<&Msg>, f: Option<&Msg>) -> Result<u32> {
        let (m, p, f) = (m.map(Msg::to_ffi_owned), p.map(Msg::to_ffi_owned), f.map(Msg::to_ffi_owned));
        let mut id = 0;
        self.check(unsafe { (self.fns.start_filter)(c, t, opt_ptr(&m), opt_ptr(&p), opt_ptr(&f), &mut id) })?;
        Ok(id)
    }
    fn stop_msg_filter(&mut self, c: u32, id: u32) -> Result<()> {
        self.check(unsafe { (self.fns.stop_filter)(c, id) })
    }
    fn set_programming_voltage(&mut self, d: u32, p: u32, v: u32) -> Result<()> {
        self.check(unsafe { (self.fns.set_prog_v)(d, p, v) })
    }
    fn read_version(&mut self, d: u32) -> Result<Version> {
        let mut fw = [0 as c_char; 256];
        let mut dll = [0 as c_char; 256];
        let mut api = [0 as c_char; 256];
        self.check(unsafe { (self.fns.read_version)(d, fw.as_mut_ptr(), dll.as_mut_ptr(), api.as_mut_ptr()) })?;
        let s = |b: &[c_char]| unsafe { CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned();
        Ok(Version { firmware: s(&fw), dll: s(&dll), api: s(&api) })
    }
    fn ioctl(&mut self, h: u32, id: u32, input: IoctlIn) -> Result<IoctlOut> {
        unsafe {
            match (id, input) {
                (READ_VBATT | READ_PROG_VOLTAGE, _) => {
                    let mut v: u32 = 0;
                    self.check((self.fns.ioctl)(h, id, std::ptr::null_mut(), &mut v as *mut u32 as *mut c_void))?;
                    Ok(IoctlOut::U32(v))
                }
                (GET_CONFIG | SET_CONFIG, IoctlIn::Config(pairs)) => {
                    let mut cfg: Vec<SCONFIG> = pairs.iter().map(|&(p, v)| SCONFIG { Parameter: p, Value: v }).collect();
                    let mut list = SCONFIG_LIST { NumOfParams: cfg.len() as u32, ConfigPtr: cfg.as_mut_ptr() };
                    self.check((self.fns.ioctl)(h, id, &mut list as *mut _ as *mut c_void, std::ptr::null_mut()))?;
                    if id == GET_CONFIG {
                        Ok(IoctlOut::Config(cfg.iter().map(|c| (c.Parameter, c.Value)).collect()))
                    } else {
                        Ok(IoctlOut::None)
                    }
                }
                (FIVE_BAUD_INIT, IoctlIn::Bytes(mut b)) => {
                    let mut inp = SBYTE_ARRAY { NumOfBytes: b.len() as u32, BytePtr: b.as_mut_ptr() };
                    let mut out_buf = [0u8; 64];
                    let mut out = SBYTE_ARRAY { NumOfBytes: out_buf.len() as u32, BytePtr: out_buf.as_mut_ptr() };
                    self.check((self.fns.ioctl)(h, id, &mut inp as *mut _ as *mut c_void, &mut out as *mut _ as *mut c_void))?;
                    let n = (out.NumOfBytes as usize).min(out_buf.len());
                    Ok(IoctlOut::Bytes(out_buf[..n].to_vec()))
                }
                (FAST_INIT, IoctlIn::Msg(m)) => {
                    let mut inp = m.to_ffi_owned();
                    let mut out = Box::<PASSTHRU_MSG>::default();
                    self.check((self.fns.ioctl)(h, id, &mut *inp as *mut _ as *mut c_void, &mut *out as *mut _ as *mut c_void))?;
                    Ok(IoctlOut::Msg(Msg::from_ffi(&*out)))
                }
                (ADD_TO_FUNCT_MSG_LOOKUP_TABLE | DELETE_FROM_FUNCT_MSG_LOOKUP_TABLE, IoctlIn::Bytes(mut b)) => {
                    let mut inp = SBYTE_ARRAY { NumOfBytes: b.len() as u32, BytePtr: b.as_mut_ptr() };
                    self.check((self.fns.ioctl)(h, id, &mut inp as *mut _ as *mut c_void, std::ptr::null_mut()))?;
                    Ok(IoctlOut::None)
                }
                (_, IoctlIn::None) => {
                    self.check((self.fns.ioctl)(h, id, std::ptr::null_mut(), std::ptr::null_mut()))?;
                    Ok(IoctlOut::None)
                }
                _ => Err(Error::new(ERR_INVALID_IOCTL_ID)),
            }
        }
    }
}
