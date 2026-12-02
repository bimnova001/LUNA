use serde::{Deserialize, Serialize};

/// Stable identity of a physical monitor, read from its EDID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EdidId {
    pub manufacturer: u16,
    pub product: u16,
    pub serial: u32,
}

/// Key used to keep a wallpaper assignment attached to the same physical monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorKey {
    /// Present when the monitor reports EDID (almost always).
    pub edid: Option<EdidId>,
    /// `EnumDisplayDevices` DeviceID, e.g. `MONITOR\DEL41B2\{...}\0001`.
    pub device_id: Option<String>,
    /// `\\.\DISPLAY1` style name — used only as the last-resort fallback.
    pub device_name: String,
    pub adapter_luid: u64,
}

impl MonitorKey {
    /// Two keys name the same monitor. EDID wins whenever both have one; the
    /// device-name fallback only exists for monitors that expose no EDID.
    pub fn matches(&self, other: &MonitorKey) -> bool {
        match (self.edid, other.edid) {
            (Some(a), Some(b)) => a == b,
            _ => match (&self.device_id, &other.device_id) {
                (Some(a), Some(b)) => a == b,
                _ => self.device_name == other.device_name,
            },
        }
    }
}

/// Parse the identity fields out of a 128-byte EDID block.
pub fn parse_edid(bytes: &[u8]) -> Option<EdidId> {
    const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
    if bytes.len() < 128 || bytes[..8] != HEADER {
        return None;
    }
    Some(EdidId {
        manufacturer: u16::from_be_bytes([bytes[8], bytes[9]]),
        product: u16::from_le_bytes([bytes[10], bytes[11]]),
        serial: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
    })
}

/// Parse the `EDID` registry value, which some drivers prefix with junk bytes.
pub fn edid_from_registry_blob(bytes: &[u8]) -> Option<EdidId> {
    const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
    bytes
        .windows(HEADER.len())
        .position(|window| window == HEADER)
        .and_then(|offset| parse_edid(&bytes[offset..]))
}

#[cfg(test)]
mod tests {
    use super::{EdidId, MonitorKey, edid_from_registry_blob, parse_edid};

    /// 128-byte EDID: Dell, product 0x41B2, serial 0x0A1B2C3D (manufacturer "DEL" = 0x10AC).
    const EDID_DEL_1080P: [u8; 128] = {
        let mut b = [0u8; 128];
        b[1] = 0xFF;
        b[2] = 0xFF;
        b[3] = 0xFF;
        b[4] = 0xFF;
        b[5] = 0xFF;
        b[6] = 0xFF;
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
            edid: edid.map(|(manufacturer, product, serial)| EdidId {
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
    fn registry_blob_with_prefix_garbage_is_parsed() {
        // ของจริงบางไดรเวอร์มี byte ขยะก่อน header 8 ไบต์
        let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
        blob.extend_from_slice(&EDID_DEL_1080P);
        let id = edid_from_registry_blob(&blob).expect("must find header at offset 4");
        assert_eq!(id.manufacturer, 0x10AC);
        assert_eq!(id.product, 0x41B2);
        assert_eq!(id.serial, 0x0A1B2C3D);
    }

    #[test]
    fn registry_blob_without_header_is_none() {
        assert!(edid_from_registry_blob(&[0u8; 200]).is_none());
    }

    #[test]
    fn registry_blob_truncated_after_header_is_none() {
        let blob = EDID_DEL_1080P[..64].to_vec();
        assert!(edid_from_registry_blob(&blob).is_none());
    }

    #[test]
    fn falls_back_to_device_name_when_edid_missing() {
        let a = key("\\\\.\\DISPLAY1", None);
        let b = key("\\\\.\\DISPLAY1", None);
        let c = key("\\\\.\\DISPLAY2", None);
        assert!(a.matches(&b));
        assert!(!a.matches(&c));
    }
}

