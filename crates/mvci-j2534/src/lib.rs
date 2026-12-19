//! SAE J2534-1 v04.04 pass-thru library.
//!
//! The backend is chosen at `PassThruOpen` time from the shared config file
//! (see `vci_host::config`): MINI-VCI on USB, a remote device over TCP
//! (Tailscale), another vendor's DLL, or a test device. To the diagnostic
//! application it is always just a local J2534 interface.
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::not_unsafe_ptr_arg_deref)]

use j2534_api::ffi::*;
use j2534_api::*;
use std::ffi::{c_char, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static DEVICE: Mutex<Option<Box<dyn PassThru>>> = Mutex::new(None);
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

/// Longest slice a single backend read may block while holding the lock,
/// so writes from other threads are not starved during long reads.
const READ_SLICE_MS: u32 = 20;

fn set_last(s: String) {
    if let Ok(mut g) = LAST_ERROR.lock() {
        *g = s;
    }
}

fn status(r: Result<()>) -> i32 {
    match r {
        Ok(()) => STATUS_NOERROR,
        Err(e) => {
            set_last(e.description());
            e.code
        }
    }
}

/// Run `f` with the open device, translating panics and missing device.
fn with_dev<T>(f: impl FnOnce(&mut dyn PassThru) -> Result<T>) -> Result<T> {
    match catch_unwind(AssertUnwindSafe(|| {
        let mut g = DEVICE.lock().unwrap_or_else(|p| p.into_inner());
        match g.as_mut() {
            Some(d) => f(d.as_mut()),
            None => Err(Error::new(ERR_DEVICE_NOT_CONNECTED)),
        }
    })) {
        Ok(r) => r,
        Err(_) => Err(Error::failed("internal panic")),
    }
}

fn guard(f: impl FnOnce() -> Result<()>) -> i32 {
    status(catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(Error::failed("internal panic"))))
}

unsafe fn put<T>(p: *mut T, v: T) {
    if !p.is_null() {
        p.write_unaligned(v);
    }
}

unsafe fn opt_msg(p: *const PASSTHRU_MSG) -> Option<Msg> {
    if p.is_null() { None } else { Some(Msg::from_ffi(p)) }
}

unsafe fn write_cstr(dst: *mut c_char, s: &str) {
    if dst.is_null() {
        return;
    }
    let b = s.as_bytes();
    let n = b.len().min(79);
    std::ptr::copy_nonoverlapping(b.as_ptr() as *const c_char, dst, n);
    *dst.add(n) = 0;
}

// ── API ─────────────────────────────────────────────────────────────────────

#[no_mangle]
pub extern "system" fn PassThruOpen(pName: *const c_void, pDeviceID: *mut u32) -> i32 {
    if pDeviceID.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    guard(|| {
        let cfg = vci_host::Config::load();
        vci_host::init_logging(&cfg, false);
        log::info!(
            "PassThruOpen: MiniVCI-RS {} ({}-bit), mode {:?}, config {}",
            env!("CARGO_PKG_VERSION"),
            usize::BITS,
            cfg.mode,
            vci_host::config_path().display()
        );
        let mut g = DEVICE.lock().unwrap_or_else(|p| p.into_inner());
        if g.is_some() {
            return Err(Error::new(ERR_DEVICE_IN_USE));
        }
        let name = if pName.is_null() {
            None
        } else {
            unsafe { CStr::from_ptr(pName as *const c_char) }.to_str().ok().map(str::to_string)
        };
        let mut dev = vci_host::make_backend(&cfg, cfg.mode)?;
        let id = dev.open(name.as_deref())?;
        unsafe { put(pDeviceID, id) };
        *g = Some(dev);
        Ok(())
    })
}

#[no_mangle]
pub extern "system" fn PassThruClose(DeviceID: u32) -> i32 {
    let r = with_dev(|d| d.close(DeviceID));
    if r.is_ok() || matches!(&r, Err(e) if e.code == ERR_DEVICE_NOT_CONNECTED) {
        // Release the backend even if the remote end vanished.
        if let Ok(mut g) = DEVICE.lock() {
            *g = None;
        }
    }
    status(r)
}

#[no_mangle]
pub extern "system" fn PassThruConnect(DeviceID: u32, ProtocolID: u32, Flags: u32, BaudRate: u32, pChannelID: *mut u32) -> i32 {
    if pChannelID.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    status(with_dev(|d| d.connect(DeviceID, ProtocolID, Flags, BaudRate)).map(|id| unsafe { put(pChannelID, id) }))
}

#[no_mangle]
pub extern "system" fn PassThruDisconnect(ChannelID: u32) -> i32 {
    status(with_dev(|d| d.disconnect(ChannelID)))
}

#[no_mangle]
pub extern "system" fn PassThruReadMsgs(ChannelID: u32, pMsg: *mut PASSTHRU_MSG, pNumMsgs: *mut u32, Timeout: u32) -> i32 {
    if pMsg.is_null() || pNumMsgs.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    let want = unsafe { pNumMsgs.read_unaligned() };
    if want == 0 {
        return STATUS_NOERROR;
    }
    let deadline = Instant::now() + Duration::from_millis(Timeout as u64);
    let mut got: u32 = 0;
    let r: Result<()> = loop {
        let remaining_ms = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
        let slice = remaining_ms.min(READ_SLICE_MS);
        match with_dev(|d| d.read_msgs(ChannelID, want - got, slice)) {
            Ok(msgs) => {
                for m in msgs.iter().take((want - got) as usize) {
                    unsafe { m.to_ffi(pMsg.add(got as usize)) };
                    got += 1;
                }
            }
            Err(e) => break Err(e),
        }
        if got >= want || Timeout == 0 || Instant::now() >= deadline {
            break Ok(());
        }
        if slice == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    unsafe { put(pNumMsgs, got) };
    match r {
        Err(e) if got == 0 => status(Err(e)),
        _ if got == 0 && Timeout == 0 => status(Err(Error::new(ERR_BUFFER_EMPTY))),
        _ if got == 0 => status(Err(Error::new(ERR_TIMEOUT))),
        _ => STATUS_NOERROR,
    }
}

#[no_mangle]
pub extern "system" fn PassThruWriteMsgs(ChannelID: u32, pMsg: *mut PASSTHRU_MSG, pNumMsgs: *mut u32, Timeout: u32) -> i32 {
    if pMsg.is_null() || pNumMsgs.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    let n = unsafe { pNumMsgs.read_unaligned() };
    let msgs: Vec<Msg> = (0..n as usize).map(|i| unsafe { Msg::from_ffi(pMsg.add(i)) }).collect();
    let r = with_dev(|d| d.write_msgs(ChannelID, &msgs, Timeout));
    unsafe { put(pNumMsgs, *r.as_ref().unwrap_or(&0)) };
    status(r.map(|_| ()))
}

#[no_mangle]
pub extern "system" fn PassThruStartPeriodicMsg(ChannelID: u32, pMsg: *const PASSTHRU_MSG, pMsgID: *mut u32, TimeInterval: u32) -> i32 {
    if pMsg.is_null() || pMsgID.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    if !(5..=65535).contains(&TimeInterval) {
        return status(Err(Error::new(ERR_INVALID_TIME_INTERVAL)));
    }
    let m = unsafe { Msg::from_ffi(pMsg) };
    status(with_dev(|d| d.start_periodic_msg(ChannelID, &m, TimeInterval)).map(|id| unsafe { put(pMsgID, id) }))
}

#[no_mangle]
pub extern "system" fn PassThruStopPeriodicMsg(ChannelID: u32, MsgID: u32) -> i32 {
    status(with_dev(|d| d.stop_periodic_msg(ChannelID, MsgID)))
}

#[no_mangle]
pub extern "system" fn PassThruStartMsgFilter(
    ChannelID: u32,
    FilterType: u32,
    pMaskMsg: *const PASSTHRU_MSG,
    pPatternMsg: *const PASSTHRU_MSG,
    pFlowControlMsg: *const PASSTHRU_MSG,
    pFilterID: *mut u32,
) -> i32 {
    if pFilterID.is_null() || pMaskMsg.is_null() || pPatternMsg.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    let (m, p, f) = unsafe { (opt_msg(pMaskMsg), opt_msg(pPatternMsg), opt_msg(pFlowControlMsg)) };
    status(
        with_dev(|d| d.start_msg_filter(ChannelID, FilterType, m.as_ref(), p.as_ref(), f.as_ref()))
            .map(|id| unsafe { put(pFilterID, id) }),
    )
}

#[no_mangle]
pub extern "system" fn PassThruStopMsgFilter(ChannelID: u32, FilterID: u32) -> i32 {
    status(with_dev(|d| d.stop_msg_filter(ChannelID, FilterID)))
}

#[no_mangle]
pub extern "system" fn PassThruSetProgrammingVoltage(DeviceID: u32, PinNumber: u32, Voltage: u32) -> i32 {
    status(with_dev(|d| d.set_programming_voltage(DeviceID, PinNumber, Voltage)))
}

#[no_mangle]
pub extern "system" fn PassThruReadVersion(DeviceID: u32, pFirmwareVersion: *mut c_char, pDllVersion: *mut c_char, pApiVersion: *mut c_char) -> i32 {
    if pFirmwareVersion.is_null() || pDllVersion.is_null() || pApiVersion.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    status(with_dev(|d| d.read_version(DeviceID)).map(|v| unsafe {
        write_cstr(pFirmwareVersion, &v.firmware);
        write_cstr(pDllVersion, &v.dll);
        write_cstr(pApiVersion, &v.api);
    }))
}

#[no_mangle]
pub extern "system" fn PassThruGetLastError(pErrorDescription: *mut c_char) -> i32 {
    if pErrorDescription.is_null() {
        return ERR_NULL_PARAMETER;
    }
    let s = LAST_ERROR.lock().map(|g| g.clone()).unwrap_or_default();
    unsafe { write_cstr(pErrorDescription, &s) };
    STATUS_NOERROR
}

#[no_mangle]
pub extern "system" fn PassThruIoctl(HandleID: u32, IoctlID: u32, pInput: *mut c_void, pOutput: *mut c_void) -> i32 {
    let input = match unsafe { decode_ioctl_input(IoctlID, pInput) } {
        Ok(i) => i,
        Err(e) => return status(Err(e)),
    };
    if matches!(IoctlID, READ_VBATT | READ_PROG_VOLTAGE | FIVE_BAUD_INIT | FAST_INIT) && pOutput.is_null() {
        return status(Err(Error::new(ERR_NULL_PARAMETER)));
    }
    status(with_dev(|d| d.ioctl(HandleID, IoctlID, input)).and_then(|out| unsafe { encode_ioctl_output(IoctlID, out, pInput, pOutput) }))
}

unsafe fn decode_ioctl_input(id: u32, p: *mut c_void) -> Result<IoctlIn> {
    let need = || if p.is_null() { Err(Error::new(ERR_NULL_PARAMETER)) } else { Ok(()) };
    Ok(match id {
        GET_CONFIG | SET_CONFIG => {
            need()?;
            let list = &*(p as *const SCONFIG_LIST);
            if list.NumOfParams > 0 && list.ConfigPtr.is_null() {
                return Err(Error::new(ERR_NULL_PARAMETER));
            }
            let items = std::slice::from_raw_parts(list.ConfigPtr, list.NumOfParams as usize);
            IoctlIn::Config(items.iter().map(|c| (c.Parameter, c.Value)).collect())
        }
        FIVE_BAUD_INIT | ADD_TO_FUNCT_MSG_LOOKUP_TABLE | DELETE_FROM_FUNCT_MSG_LOOKUP_TABLE => {
            need()?;
            let a = &*(p as *const SBYTE_ARRAY);
            if a.NumOfBytes > 0 && a.BytePtr.is_null() {
                return Err(Error::new(ERR_NULL_PARAMETER));
            }
            IoctlIn::Bytes(std::slice::from_raw_parts(a.BytePtr, a.NumOfBytes as usize).to_vec())
        }
        FAST_INIT => {
            need()?;
            IoctlIn::Msg(Msg::from_ffi(p as *const PASSTHRU_MSG))
        }
        _ => IoctlIn::None,
    })
}

unsafe fn encode_ioctl_output(id: u32, out: IoctlOut, pin: *mut c_void, pout: *mut c_void) -> Result<()> {
    match out {
        IoctlOut::None => {}
        IoctlOut::U32(v) => put(pout as *mut u32, v),
        IoctlOut::Config(vals) => {
            // GET_CONFIG writes the values back into the caller's SCONFIG array.
            let list = &*(pin as *const SCONFIG_LIST);
            let items = std::slice::from_raw_parts_mut(list.ConfigPtr, list.NumOfParams as usize);
            for (item, (_, v)) in items.iter_mut().zip(vals) {
                item.Value = v;
            }
        }
        IoctlOut::Bytes(b) => {
            let a = &mut *(pout as *mut SBYTE_ARRAY);
            if a.BytePtr.is_null() {
                return Err(Error::new(ERR_NULL_PARAMETER));
            }
            // Applications usually pass a 2-byte buffer for the key bytes.
            let cap = if a.NumOfBytes == 0 { b.len() } else { a.NumOfBytes as usize };
            let n = b.len().min(cap);
            std::ptr::copy_nonoverlapping(b.as_ptr(), a.BytePtr, n);
            a.NumOfBytes = n as u32;
        }
        IoctlOut::Msg(m) => m.to_ffi(pout as *mut PASSTHRU_MSG),
    }
    let _ = id;
    Ok(())
}
