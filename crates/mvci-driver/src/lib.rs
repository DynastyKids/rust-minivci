//! XHorse MINI-VCI J2534 driver (Rust port of falcon35180/MVCI-J2534).
pub mod device;
pub mod protocol;
pub mod sim;

pub use device::{usb_match, Mvci};

#[cfg(test)]
mod tests {
    use super::*;
    use j2534_api::*;

    #[test]
    fn full_session_against_simulator() {
        let mut d = Mvci::with_link(sim::spawn());
        let dev = d.open(None).unwrap();
        assert_eq!(d.open(None).unwrap_err().code, ERR_DEVICE_IN_USE);
        let v = d.read_version(dev).unwrap();
        assert_eq!(v.firmware, "MVCI-SIM 1.0");
        let ch = d.connect(dev, ISO15765, 0, 500_000).unwrap();
        assert_eq!(d.connect(dev, ISO15765, 0, 500_000).unwrap_err().code, ERR_CHANNEL_IN_USE);

        let mask = Msg::new(ISO15765, 0, vec![0xFF, 0xFF, 0xFF, 0xFF]);
        let pat = Msg::new(ISO15765, 0, vec![0, 0, 0x07, 0xE8]);
        let fc = Msg::new(ISO15765, 0, vec![0, 0, 0x07, 0xE0]);
        let f = d.start_msg_filter(ch, FLOW_CONTROL_FILTER, Some(&mask), Some(&pat), Some(&fc)).unwrap();

        // nothing to read yet
        assert!(d.read_msgs(ch, 4, 0).unwrap().is_empty());
        let m = Msg::new(ISO15765, 0, vec![0, 0, 0x07, 0xE0, 0x10, 0x03]);
        assert_eq!(d.write_msgs(ch, &[m.clone(), m.clone()], 100).unwrap(), 2);
        let rx = d.read_msgs(ch, 10, 50).unwrap();
        assert_eq!(rx.len(), 2);
        assert_eq!(rx[0].data, m.data);
        assert_eq!(rx[0].rx_status, 1);

        assert_eq!(d.ioctl(dev, READ_VBATT, IoctlIn::None).unwrap(), IoctlOut::U32(12_345));
        d.ioctl(ch, SET_CONFIG, IoctlIn::Config(vec![(DATA_RATE, 500_000), (LOOPBACK, 1)])).unwrap();
        assert_eq!(
            d.ioctl(ch, GET_CONFIG, IoctlIn::Config(vec![(DATA_RATE, 0), (LOOPBACK, 0)])).unwrap(),
            IoctlOut::Config(vec![(DATA_RATE, 500_000), (LOOPBACK, 1)])
        );
        d.ioctl(ch, CLEAR_RX_BUFFER, IoctlIn::None).unwrap();
        assert_eq!(d.ioctl(ch, 0x77, IoctlIn::None).unwrap_err().code, ERR_INVALID_IOCTL_ID);

        d.stop_msg_filter(ch, f).unwrap();
        assert_eq!(d.stop_msg_filter(ch, f).unwrap_err().code, ERR_INVALID_FILTER_ID);
        d.disconnect(ch).unwrap();
        d.close(dev).unwrap();
        assert_eq!(d.connect(dev, CAN, 0, 500_000).unwrap_err().code, ERR_DEVICE_NOT_CONNECTED);
    }
}
