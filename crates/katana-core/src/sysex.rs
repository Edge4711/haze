//! Roland SysEx framing for the KATANA MkII (model id 00 00 00 33).
//!
//! Addresses on the wire are 4 × 7-bit bytes. Internally we use *linear* addresses
//! (the 28-bit value those bytes encode) so offsets can be added with plain `+`.

pub const ROLAND: u8 = 0x41;
pub const MODEL_ID: [u8; 4] = [0x00, 0x00, 0x00, 0x33];
/// KATANA Gen 3: a 3-byte model id, from a BOSS Tone Studio session captured on a KATANA-100
/// GEN 3 (fw 1.07, issue #1). Identity family `07 05`.
pub const GEN3_MODEL_ID: [u8; 3] = [0x01, 0x05, 0x07];
pub const GEN3_FAMILY: [u8; 2] = [0x07, 0x05];
pub const RQ1: u8 = 0x11;
pub const DT1: u8 = 0x12;

/// Linear address of a 7-bit-notation address such as `0x6000_0000`.
pub const fn lin(addr7: u32) -> u32 {
    ((addr7 & 0x7f00_0000) >> 3)
        | ((addr7 & 0x007f_0000) >> 2)
        | ((addr7 & 0x0000_7f00) >> 1)
        | (addr7 & 0x7f)
}

/// 4 wire bytes of a linear address.
pub const fn addr_bytes(lin: u32) -> [u8; 4] {
    [
        ((lin >> 21) & 0x7f) as u8,
        ((lin >> 14) & 0x7f) as u8,
        ((lin >> 7) & 0x7f) as u8,
        (lin & 0x7f) as u8,
    ]
}

pub const fn from_bytes(b: [u8; 4]) -> u32 {
    ((b[0] as u32) << 21) | ((b[1] as u32) << 14) | ((b[2] as u32) << 7) | b[3] as u32
}

/// Temporary (edit buffer / currently sounding) patch.
pub const TEMP_PATCH: u32 = lin(0x6000_0000);
/// User patch slot: 0 = PANEL, 1..=4 = A:CH1-4, 5..=8 = B:CH1-4.
pub const fn user_patch(slot: u8) -> u32 {
    lin(0x1000_0000) + (slot as u32) * lin(0x0001_0000)
}
pub const CURRENT_PATCH_NUMBER: u32 = lin(0x0001_0000);
pub const EDITOR_COMMUNICATION_LEVEL: u32 = lin(0x7f00_0000);
pub const EDITOR_COMMUNICATION_MODE: u32 = lin(0x7f00_0001);
pub const PATCH_SELECT: u32 = lin(0x7f00_0100);
pub const PATCH_WRITE: u32 = lin(0x7f00_0104);
/// Gen 3 only. Writing a stored patch's memory does not make the amp load it: BOSS Tone Studio
/// follows with PREVIEW_MUTE = 1 and then EXPORT = `40 <slot>`, which the amp echoes when done.
pub const GEN3_PREVIEW_MUTE: u32 = lin(0x7f01_0109);
pub const GEN3_EXPORT: u32 = lin(0x7f01_010a);

pub const SLOT_COUNT: u8 = 9;
pub const SLOT_LABELS: [&str; 9] = ["PANEL", "A1", "A2", "A3", "A4", "B1", "B2", "B3", "B4"];

fn checksum(bytes: &[u8]) -> u8 {
    let sum: u32 = bytes.iter().map(|&b| b as u32).sum();
    ((128 - (sum % 128)) % 128) as u8
}

fn frame(model: &[u8], dev: u8, cmd: u8, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(body.len() + 10);
    m.extend_from_slice(&[0xF0, ROLAND, dev]);
    m.extend_from_slice(model);
    m.push(cmd);
    m.extend_from_slice(body);
    m.push(checksum(body));
    m.push(0xF7);
    m
}

pub fn dt1(dev: u8, addr: u32, data: &[u8]) -> Vec<u8> {
    dt1_model(&MODEL_ID, dev, addr, data)
}

/// DT1 with another model id (KATANA Gen 3).
pub fn dt1_model(model: &[u8], dev: u8, addr: u32, data: &[u8]) -> Vec<u8> {
    let mut body = addr_bytes(addr).to_vec();
    body.extend_from_slice(data);
    frame(model, dev, DT1, &body)
}

pub fn rq1(dev: u8, addr: u32, size: u32) -> Vec<u8> {
    rq1_model(&MODEL_ID, dev, addr, size)
}

/// RQ1 with another model id (KATANA Gen 3).
pub fn rq1_model(model: &[u8], dev: u8, addr: u32, size: u32) -> Vec<u8> {
    let mut body = addr_bytes(addr).to_vec();
    body.extend_from_slice(&addr_bytes(size));
    frame(model, dev, RQ1, &body)
}

pub const IDENTITY_REQUEST: [u8; 6] = [0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7];

/// Device id from an Identity Reply if it is a KATANA (family 0x33).
pub fn parse_identity(msg: &[u8]) -> Option<u8> {
    parse_identity_full(msg)
        .filter(|i| i.family[0] == 0x33)
        .map(|i| i.dev)
}

/// Universal Identity Reply of any Roland/BOSS device:
/// `F0 7E dev 06 02 41 fam fam num num ver ver ver ver F7`.
/// Kept whole so a report from an amp Haze does not know (Mk1, Gen 3) carries everything needed
/// to tell the models apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    pub dev: u8,
    pub family: [u8; 2],
    pub number: [u8; 2],
    pub version: [u8; 4],
}

impl Identity {
    /// `fam 33 03 · num 00 00 · ver 05 00 00 00`
    pub fn hex(&self) -> String {
        let h = |b: &[u8]| {
            b.iter()
                .map(|x| format!("{x:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        format!(
            "fam {} · num {} · ver {}",
            h(&self.family),
            h(&self.number),
            h(&self.version)
        )
    }
}

pub fn parse_identity_full(msg: &[u8]) -> Option<Identity> {
    if msg.len() < 15
        || msg[0] != 0xF0
        || msg[1] != 0x7E
        || msg[3] != 0x06
        || msg[4] != 0x02
        || msg[5] != ROLAND
    {
        return None;
    }
    Some(Identity {
        dev: msg[2],
        family: [msg[6], msg[7]],
        number: [msg[8], msg[9]],
        version: [msg[10], msg[11], msg[12], msg[13]],
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dt1 {
    pub addr: u32,
    pub data: Vec<u8>,
}

/// Parse an incoming DT1; returns None for anything else or a bad checksum.
pub fn parse_dt1(msg: &[u8]) -> Option<Dt1> {
    parse_dt1_model(&MODEL_ID, msg)
}

/// [`parse_dt1`] for another model id.
pub fn parse_dt1_model(model: &[u8], msg: &[u8]) -> Option<Dt1> {
    let n = model.len();
    // F0 41 dev <model> 12 <4 addr> <≥1 data> sum F7
    if msg.len() < n + 10
        || msg[0] != 0xF0
        || msg[1] != ROLAND
        || msg[3..3 + n] != *model
        || msg[3 + n] != DT1
        || *msg.last()? != 0xF7
    {
        return None;
    }
    let body = &msg[4 + n..msg.len() - 2];
    if checksum(body) != msg[msg.len() - 2] {
        return None;
    }
    Some(Dt1 {
        addr: from_bytes([body[0], body[1], body[2], body[3]]),
        data: body[4..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addr_roundtrip() {
        assert_eq!(addr_bytes(TEMP_PATCH), [0x60, 0, 0, 0]);
        assert_eq!(addr_bytes(user_patch(8)), [0x10, 0x08, 0, 0]);
        // 7-bit carry: 0x0100 + 0x7f + 1
        assert_eq!(addr_bytes(lin(0x0000_017f) + 1), [0, 0, 0x02, 0x00]);
    }

    #[test]
    fn rq1_matches_captured() {
        // Verified against the real amp: request of the current patch name.
        let m = rq1(0x00, TEMP_PATCH, 16);
        assert_eq!(
            m,
            vec![0xF0, 0x41, 0x00, 0, 0, 0, 0x33, 0x11, 0x60, 0, 0, 0, 0, 0, 0, 0x10, 0x10, 0xF7]
        );
    }

    #[test]
    fn dt1_parse_captured_reply() {
        // Captured reply: "Bohemian Rhapsod"
        let raw = "F0 41 00 00 00 00 33 12 60 00 00 00 42 6F 68 65 6D 69 61 6E 20 52 68 61 70 73 6F 64 0C F7";
        let b: Vec<u8> = raw
            .split(' ')
            .map(|h| u8::from_str_radix(h, 16).unwrap())
            .collect();
        let d = parse_dt1(&b).unwrap();
        assert_eq!(d.addr, TEMP_PATCH);
        assert_eq!(d.data, b"Bohemian Rhapsod");
        assert_eq!(dt1(0, TEMP_PATCH, b"Bohemian Rhapsod"), b);
    }

    fn bytes(raw: &str) -> Vec<u8> {
        raw.split(' ')
            .map(|h| u8::from_str_radix(h, 16).unwrap())
            .collect()
    }

    #[test]
    fn gen3_framing_matches_the_bts_capture() {
        // KATANA-100 GEN 3 → BOSS Tone Studio (issue #1): BASS knob report and the temp patch name
        let knob = bytes("F0 41 10 01 05 07 12 20 00 06 02 32 26 F7");
        let d = parse_dt1_model(&GEN3_MODEL_ID, &knob).unwrap();
        assert_eq!(addr_bytes(d.addr), [0x20, 0x00, 0x06, 0x02]);
        assert_eq!(d.data, [0x32]);
        let name = bytes("F0 41 10 01 05 07 12 20 00 00 00 50 72 6F 20 4D 45 54 20 33 20 20 20 20 20 20 20 76 F7");
        assert_eq!(
            parse_dt1_model(&GEN3_MODEL_ID, &name).unwrap().data,
            b"Pro MET 3       "
        );
        // the one-byte reply under the minimum length of a 4-byte model id still parses
        let mode = bytes("F0 41 10 01 05 07 12 7F 00 00 00 01 00 F7");
        assert_eq!(parse_dt1_model(&GEN3_MODEL_ID, &mode).unwrap().data, [0x01]);
        // a Gen 3 message is not a MkII one, and the other way round
        assert_eq!(parse_dt1(&knob), None);
        assert_eq!(
            parse_dt1_model(
                &GEN3_MODEL_ID,
                &bytes("F0 41 00 00 00 00 33 12 60 00 00 00 42 0C F7")
            ),
            None
        );
        // RQ1 frame: same header, 4-byte address and size, Roland checksum
        assert_eq!(
            rq1_model(&GEN3_MODEL_ID, 0x10, lin(0x2000_0000), 16),
            bytes("F0 41 10 01 05 07 11 20 00 00 00 00 00 00 10 50 F7")
        );
    }

    #[test]
    fn identity() {
        let r = [
            0xF0, 0x7E, 0x00, 0x06, 0x02, 0x41, 0x33, 0x03, 0, 0, 5, 0, 0, 0, 0xF7,
        ];
        assert_eq!(parse_identity(&r), Some(0));
        let i = parse_identity_full(&r).unwrap();
        assert_eq!(i.hex(), "fam 33 03 · num 00 00 · ver 05 00 00 00");
        // another Roland family: identified, but not taken for a KATANA
        let other = [
            0xF0, 0x7E, 0x10, 0x06, 0x02, 0x41, 0x5A, 0x04, 1, 0, 1, 0, 0, 0, 0xF7,
        ];
        assert_eq!(parse_identity(&other), None);
        assert_eq!(parse_identity_full(&other).map(|i| i.dev), Some(0x10));
        assert_eq!(parse_identity_full(&r[..8]), None);
    }
}
