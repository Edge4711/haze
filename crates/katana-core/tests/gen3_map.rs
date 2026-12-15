//! The generated KATANA Gen 3 map against a BOSS Tone Studio session captured on a
//! KATANA-100 GEN 3 (fw 1.07, issue #1): the RQ1 sizes BTS asks for and the addresses the amp
//! reports when its panel controls move.

use katana_core::map::{ParamKind, GEN3_PATCH_BLOCKS};
use katana_core::sysex::{addr_bytes, lin};

/// Every patch block BTS reads, as `20 hi lo 00` and the size it asks for. A block over one
/// 128-byte page is read in two requests; their sizes are added here.
const BTS_READS: [([u8; 2], usize); 80] = [
    ([0x00, 0x00], 16),
    ([0x00, 0x02], 3),
    ([0x00, 0x04], 5),
    ([0x00, 0x06], 10),
    ([0x00, 0x08], 6),
    ([0x00, 0x0A], 8),
    ([0x00, 0x0C], 8),
    ([0x00, 0x0E], 8),
    ([0x00, 0x10], 1),
    ([0x00, 0x12], 1),
    ([0x00, 0x14], 1),
    ([0x00, 0x16], 1),
    ([0x00, 0x18], 1),
    ([0x00, 0x1A], 1),
    ([0x00, 0x1C], 225),
    ([0x00, 0x1E], 225),
    ([0x00, 0x20], 225),
    ([0x00, 0x22], 225),
    ([0x00, 0x24], 225),
    ([0x00, 0x26], 225),
    ([0x00, 0x28], 17),
    ([0x00, 0x2A], 17),
    ([0x00, 0x2C], 17),
    ([0x00, 0x2E], 17),
    ([0x00, 0x30], 17),
    ([0x00, 0x32], 17),
    ([0x00, 0x34], 13),
    ([0x00, 0x36], 13),
    ([0x00, 0x38], 13),
    ([0x00, 0x3A], 2),
    ([0x00, 0x3C], 10),
    ([0x00, 0x3E], 14),
    ([0x00, 0x40], 1),
    ([0x00, 0x42], 2),
    ([0x00, 0x44], 2),
    ([0x00, 0x46], 2),
    ([0x00, 0x48], 3),
    ([0x00, 0x4A], 15),
    ([0x00, 0x4C], 3),
    ([0x00, 0x4E], 3),
    ([0x00, 0x50], 11),
    ([0x00, 0x52], 11),
    ([0x00, 0x54], 11),
    ([0x00, 0x56], 11),
    ([0x00, 0x58], 3),
    ([0x00, 0x5A], 5),
    ([0x00, 0x5C], 34),
    ([0x00, 0x5E], 1),
    ([0x00, 0x60], 34),
    ([0x00, 0x62], 49),
    ([0x00, 0x64], 49),
    ([0x00, 0x66], 2),
    ([0x00, 0x68], 3),
    ([0x00, 0x6A], 3),
    ([0x00, 0x6C], 1),
    ([0x00, 0x6E], 1),
    ([0x00, 0x70], 34),
    ([0x00, 0x72], 34),
    ([0x00, 0x74], 49),
    ([0x00, 0x76], 49),
    ([0x00, 0x78], 49),
    ([0x00, 0x7A], 49),
    ([0x00, 0x7C], 1),
    ([0x00, 0x7E], 1),
    ([0x01, 0x00], 34),
    ([0x01, 0x02], 34),
    ([0x01, 0x04], 49),
    ([0x01, 0x06], 49),
    ([0x01, 0x08], 49),
    ([0x01, 0x0A], 49),
    ([0x01, 0x0C], 1),
    ([0x01, 0x0E], 1),
    ([0x01, 0x10], 34),
    ([0x01, 0x12], 34),
    ([0x01, 0x14], 49),
    ([0x01, 0x16], 49),
    ([0x01, 0x18], 49),
    ([0x01, 0x1A], 49),
    ([0x01, 0x1C], 5),
    ([0x01, 0x1E], 1),
];

fn block(key: &str) -> &'static katana_core::map::BlockDef {
    GEN3_PATCH_BLOCKS
        .iter()
        .find(|b| b.key == key)
        .unwrap_or_else(|| panic!("{key} missing"))
}

/// Wire address of a parameter in the edit buffer (patch area at 20 00 00 00).
fn wire(key: &str, prm: &str) -> [u8; 4] {
    let b = block(key);
    let p = b
        .params
        .iter()
        .find(|p| p.prm == prm)
        .unwrap_or_else(|| panic!("{key}/{prm} missing"));
    addr_bytes(lin(0x2000_0000) + b.addr + p.off as u32)
}

#[test]
fn every_block_has_the_size_bts_reads() {
    assert_eq!(GEN3_PATCH_BLOCKS.len(), BTS_READS.len());
    for (hl, size) in BTS_READS {
        let rel = ((hl[0] as u32) << 14) | ((hl[1] as u32) << 7);
        let b = GEN3_PATCH_BLOCKS
            .iter()
            .find(|b| b.addr == rel)
            .unwrap_or_else(|| panic!("no block at 20 {:02X} {:02X} 00", hl[0], hl[1]));
        assert_eq!(b.len, size, "{}", b.key);
    }
}

#[test]
fn panel_controls_sit_where_the_amp_reports_them() {
    // knobs, turned min to max in the capture
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_GAIN"),
        [0x20, 0x00, 0x06, 0x00]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_VOLUME"),
        [0x20, 0x00, 0x06, 0x01]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_BASS"),
        [0x20, 0x00, 0x06, 0x02]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_MIDDLE"),
        [0x20, 0x00, 0x06, 0x03]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_TREBLE"),
        [0x20, 0x00, 0x06, 0x04]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_PRESENCE"),
        [0x20, 0x00, 0x06, 0x05]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_TYPE"),
        [0x20, 0x00, 0x06, 0x07]
    );
    assert_eq!(
        wire("AMP", "PRMID_PATCH_AMP_PREAMP_VARIATION"),
        [0x20, 0x00, 0x06, 0x09]
    );
    // buttons
    assert_eq!(
        wire("COLOR", "PRMID_PATCH_COLOR_BOOSTER_COLOR"),
        [0x20, 0x00, 0x04, 0x00]
    );
    assert_eq!(
        wire("COLOR", "PRMID_PATCH_COLOR_REVERB_COLOR"),
        [0x20, 0x00, 0x04, 0x04]
    );
    assert_eq!(
        wire("SW", "PRMID_PATCH_SW_BOOSTER_SW"),
        [0x20, 0x00, 0x08, 0x00]
    );
    assert_eq!(
        wire("SW", "PRMID_PATCH_SW_REVERB_SW"),
        [0x20, 0x00, 0x08, 0x05]
    );
    assert_eq!(
        wire("SOLO_COM", "PRMID_PATCH_SOLO_COM_SW"),
        [0x20, 0x00, 0x3A, 0x00]
    );
    assert_eq!(
        wire("CONTOUR_COM", "PRMID_PATCH_CONTOUR_COM_KNOB"),
        [0x20, 0x00, 0x40, 0x00]
    );
    // effect knob positions, read-only, 20 01 1C 0x
    assert_eq!(block("PATCH_KNOB_READONLY").addr, lin(0x0001_1C00));
    // TAP writes the 4-nibble delay time
    let t = block("DELAY(1)")
        .params
        .iter()
        .find(|p| p.prm == "PRMID_PATCH_DELAY_TIME")
        .unwrap();
    assert_eq!(t.kind, ParamKind::N4);
    assert_eq!(
        wire("DELAY(1)", "PRMID_PATCH_DELAY_TIME"),
        [0x20, 0x00, 0x28, 0x01]
    );
}

#[test]
fn four_nibble_values_round_trip() {
    let t = block("DELAY(1)")
        .params
        .iter()
        .find(|p| p.prm == "PRMID_PATCH_DELAY_TIME")
        .unwrap();
    assert_eq!(t.width(), 4);
    assert_eq!(t.encode(500), [0x0, 0x1, 0xF, 0x4]);
    assert_eq!(t.decode(&[0x0, 0x1, 0xF, 0x4]), 500);
    assert_eq!(t.decode(&t.encode(2000)), 2000);
    // clamped to the map's range
    assert_eq!(t.decode(&t.encode(9999)), 2000);
}

#[test]
fn select_box_labels_come_through() {
    let r = block("OTHER")
        .params
        .iter()
        .find(|p| p.prm == "PRMID_PATCH_OTHER_CABINET_RESONANCE")
        .unwrap();
    assert_eq!(r.label(0), Some("VINTAGE"));
    assert_eq!(r.label(2), Some("DEEP"));
    let d = block("DELAY(1)")
        .params
        .iter()
        .find(|p| p.prm == "PRMID_PATCH_DELAY_TYPE")
        .unwrap();
    assert_eq!(d.label(7), Some("SDE-3000"));
}
