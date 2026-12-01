use super::{MonitorKey, parse_edid};

/// 128-byte EDID: Dell, product 0x41B2, serial 0x0A1B2C3D (manufacturer "DEL" = 0x10AC).
const EDID_DEL_1080P: [u8; 128] = {
    let mut b = [0u8; 128];
    b[0] = 0x00;
    b[1] = 0xFF;
    b[2] = 0xFF;
    b[3] = 0xFF;
    b[4] = 0xFF;
    b[5] = 0xFF;
    b[6] = 0xFF;
    b[7] = 0x00;
    // "DEL" packed 5 bits per letter: 00100 00101 01100 = 0x10AC (big endian)
    b[8] = 0x10;
    b[9] = 0xAC;
    // product code 0x41B2 little endian
    b[10] = 0xB2;
    b[11] = 0x41;
    // serial 0x0A1B2C3D little endian
    b[12] = 0x3D;
    b[13] = 0x2C;
    b[14] = 0x1B;
    b[15] = 0x0A;
    b
};

fn key(name: &str, edid: Option<(u16, u16, u32)>) -> MonitorKey {
    MonitorKey {
        edid: edid.map(|(manufacturer, product, serial)| super::EdidId {
            manufacturer,
            product,
            serial,
        }),
        device_id: Some(format!("MONITOR\\DEL41B2\\{name}")),
        device_name: name.to_string(),
        adapter_luid: 1,
    }
}

#[test]
fn parses_manufacturer_product_serial_from_edid() {
    let id = parse_edid(&EDID_DEL_1080P).expect("valid edid");
    assert_eq!(id.manufacturer, 0x10AC);
    assert_eq!(id.product, 0x41B2);
    assert_eq!(id.serial, 0x0A1B2C3D);
}

#[test]
fn rejects_short_or_wrong_header() {
    assert!(parse_edid(&[0u8; 64]).is_none());
    let mut bad = EDID_DEL_1080P;
    bad[0] = 0x11;
    assert!(parse_edid(&bad).is_none());
}

#[test]
fn edid_wins_over_device_name() {
    let a = key("\\\\.\\DISPLAY1", Some((1, 2, 3)));
    let b = key("\\\\.\\DISPLAY2", Some((1, 2, 3)));
    assert!(a.matches(&b));
}

#[test]
fn different_edid_never_matches() {
    let a = key("\\\\.\\DISPLAY1", Some((1, 2, 3)));
    let b = key("\\\\.\\DISPLAY1", Some((1, 2, 4)));
    assert!(!a.matches(&b));
}

#[test]
fn falls_back_to_device_name_when_edid_missing() {
    let a = key("\\\\.\\DISPLAY1", None);
    let b = key("\\\\.\\DISPLAY1", None);
    let c = key("\\\\.\\DISPLAY2", None);
    assert!(a.matches(&b));
    assert!(!a.matches(&c));
}
