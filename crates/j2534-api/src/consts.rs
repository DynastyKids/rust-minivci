//! SAE J2534-1 v04.04 constants.
#![allow(missing_docs)]

// ── Protocol IDs ────────────────────────────────────────────────────────────
pub const J1850VPW: u32 = 1;
pub const J1850PWM: u32 = 2;
pub const ISO9141: u32 = 3;
pub const ISO14230: u32 = 4;
pub const CAN: u32 = 5;
pub const ISO15765: u32 = 6;
pub const SCI_A_ENGINE: u32 = 7;
pub const SCI_A_TRANS: u32 = 8;
pub const SCI_B_ENGINE: u32 = 9;
pub const SCI_B_TRANS: u32 = 10;

// ── IOCTL IDs ───────────────────────────────────────────────────────────────
pub const GET_CONFIG: u32 = 0x01;
pub const SET_CONFIG: u32 = 0x02;
pub const READ_VBATT: u32 = 0x03;
pub const FIVE_BAUD_INIT: u32 = 0x04;
pub const FAST_INIT: u32 = 0x05;
pub const CLEAR_TX_BUFFER: u32 = 0x07;
pub const CLEAR_RX_BUFFER: u32 = 0x08;
pub const CLEAR_PERIODIC_MSGS: u32 = 0x09;
pub const CLEAR_MSG_FILTERS: u32 = 0x0A;
pub const CLEAR_FUNCT_MSG_LOOKUP_TABLE: u32 = 0x0B;
pub const ADD_TO_FUNCT_MSG_LOOKUP_TABLE: u32 = 0x0C;
pub const DELETE_FROM_FUNCT_MSG_LOOKUP_TABLE: u32 = 0x0D;
pub const READ_PROG_VOLTAGE: u32 = 0x0E;

// ── Config parameter IDs (subset used by tooling / logs) ────────────────────
pub const DATA_RATE: u32 = 0x01;
pub const LOOPBACK: u32 = 0x03;
pub const NODE_ADDRESS: u32 = 0x04;
pub const NETWORK_LINE: u32 = 0x05;
pub const P1_MAX: u32 = 0x07;
pub const P3_MIN: u32 = 0x0A;
pub const P4_MIN: u32 = 0x0C;
pub const ISO15765_BS: u32 = 0x1E;
pub const ISO15765_STMIN: u32 = 0x1F;

// ── Filter types ────────────────────────────────────────────────────────────
pub const PASS_FILTER: u32 = 1;
pub const BLOCK_FILTER: u32 = 2;
pub const FLOW_CONTROL_FILTER: u32 = 3;

// ── Programming voltage specials ────────────────────────────────────────────
pub const SHORT_TO_GROUND: u32 = 0xFFFF_FFFE;
pub const VOLTAGE_OFF: u32 = 0xFFFF_FFFF;

// ── Flags ───────────────────────────────────────────────────────────────────
pub const CAN_29BIT_ID: u32 = 0x0000_0100;
pub const ISO9141_NO_CHECKSUM: u32 = 0x0000_0200;
pub const CAN_ID_BOTH: u32 = 0x0000_0800;
pub const ISO9141_K_LINE_ONLY: u32 = 0x0000_1000;
pub const ISO15765_FRAME_PAD: u32 = 0x0000_0040;
pub const TX_MSG_TYPE: u32 = 0x0000_0001;

// ── Status / error codes ────────────────────────────────────────────────────
pub const STATUS_NOERROR: i32 = 0x00;
pub const ERR_NOT_SUPPORTED: i32 = 0x01;
pub const ERR_INVALID_CHANNEL_ID: i32 = 0x02;
pub const ERR_INVALID_PROTOCOL_ID: i32 = 0x03;
pub const ERR_NULL_PARAMETER: i32 = 0x04;
pub const ERR_INVALID_IOCTL_VALUE: i32 = 0x05;
pub const ERR_INVALID_FLAGS: i32 = 0x06;
pub const ERR_FAILED: i32 = 0x07;
pub const ERR_DEVICE_NOT_CONNECTED: i32 = 0x08;
pub const ERR_TIMEOUT: i32 = 0x09;
pub const ERR_INVALID_MSG: i32 = 0x0A;
pub const ERR_INVALID_TIME_INTERVAL: i32 = 0x0B;
pub const ERR_EXCEEDED_LIMIT: i32 = 0x0C;
pub const ERR_INVALID_MSG_ID: i32 = 0x0D;
pub const ERR_DEVICE_IN_USE: i32 = 0x0E;
pub const ERR_INVALID_IOCTL_ID: i32 = 0x0F;
pub const ERR_BUFFER_EMPTY: i32 = 0x10;
pub const ERR_BUFFER_FULL: i32 = 0x11;
pub const ERR_BUFFER_OVERFLOW: i32 = 0x12;
pub const ERR_PIN_INVALID: i32 = 0x13;
pub const ERR_CHANNEL_IN_USE: i32 = 0x14;
pub const ERR_MSG_PROTOCOL_ID: i32 = 0x15;
pub const ERR_INVALID_FILTER_ID: i32 = 0x16;
pub const ERR_NO_FLOW_CONTROL: i32 = 0x17;
pub const ERR_NOT_UNIQUE: i32 = 0x18;
pub const ERR_INVALID_BAUDRATE: i32 = 0x19;
pub const ERR_INVALID_DEVICE_ID: i32 = 0x1A;

/// Human-readable description of a J2534 status code (used by GetLastError).
pub fn error_text(code: i32) -> &'static str {
    const T: [&str; 27] = [
        "Success",
        "Function not supported",
        "Invalid channel ID",
        "Invalid protocol ID",
        "NULL parameter",
        "Invalid IOCTL value",
        "Invalid flags",
        "Operation failed",
        "Device not connected",
        "Timeout",
        "Invalid message",
        "Invalid time interval",
        "Exceeded limit",
        "Invalid message ID",
        "Device in use",
        "Invalid IOCTL ID",
        "Buffer empty",
        "Buffer full",
        "Buffer overflow",
        "Invalid pin number",
        "Channel in use",
        "Incorrect protocol ID",
        "Invalid filter ID",
        "No flow control filter",
        "Not unique ID",
        "Invalid baud rate",
        "Invalid device ID",
    ];
    T.get(code as usize).copied().unwrap_or("Unknown error")
}

pub fn protocol_name(id: u32) -> &'static str {
    match id {
        J1850VPW => "J1850VPW",
        J1850PWM => "J1850PWM",
        ISO9141 => "ISO9141",
        ISO14230 => "ISO14230",
        CAN => "CAN",
        ISO15765 => "ISO15765",
        SCI_A_ENGINE => "SCI_A_ENGINE",
        SCI_A_TRANS => "SCI_A_TRANS",
        SCI_B_ENGINE => "SCI_B_ENGINE",
        SCI_B_TRANS => "SCI_B_TRANS",
        _ => "?",
    }
}

pub fn ioctl_name(id: u32) -> &'static str {
    match id {
        GET_CONFIG => "GET_CONFIG",
        SET_CONFIG => "SET_CONFIG",
        READ_VBATT => "READ_VBATT",
        FIVE_BAUD_INIT => "FIVE_BAUD_INIT",
        FAST_INIT => "FAST_INIT",
        CLEAR_TX_BUFFER => "CLEAR_TX_BUFFER",
        CLEAR_RX_BUFFER => "CLEAR_RX_BUFFER",
        CLEAR_PERIODIC_MSGS => "CLEAR_PERIODIC_MSGS",
        CLEAR_MSG_FILTERS => "CLEAR_MSG_FILTERS",
        CLEAR_FUNCT_MSG_LOOKUP_TABLE => "CLEAR_FUNCT_MSG_LOOKUP_TABLE",
        ADD_TO_FUNCT_MSG_LOOKUP_TABLE => "ADD_TO_FUNCT_MSG_LOOKUP_TABLE",
        DELETE_FROM_FUNCT_MSG_LOOKUP_TABLE => "DELETE_FROM_FUNCT_MSG_LOOKUP_TABLE",
        READ_PROG_VOLTAGE => "READ_PROG_VOLTAGE",
        _ => "?",
    }
}
