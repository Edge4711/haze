//! KATANA MkII → Gen 3 patch conversion: BTS for KATANA Gen 3's own table (`ktn_mk2_model.js`,
//! the importer of MkII livesets), generated into `convert_gen.rs`.
//!
//! Most MkII parameters land 1:1 in a Gen 3 block. Effect details are copied to all three
//! colour blocks (the MkII has one block per section, a type per colour); the colour TYPE
//! assignments go to BOOSTER(1..3), FX(1..6), DELAY(1..6), REVERB(1..3) through value tables.
//! A MkII type the Gen 3 lacks becomes a default (MID BOOST, CHORUS, DIGITAL, PLATE), and
//! when that colour is the one selected, the section is switched off, as BTS does.

use crate::convert_gen::ROWS;
use crate::map::ParamKind;
use crate::model::Model;
use crate::patch::Patch;
use std::collections::HashMap;
use std::sync::OnceLock;

pub(crate) enum Op {
    /// copy into one Gen 3 block
    Same { dst: &'static str, off: u16 },
    /// copy into `<fam>(first..first+2)`
    AllColours {
        fam: &'static str,
        first: u8,
        off: u16,
    },
    /// a TYPE through a value table; -1 = no Gen 3 counterpart
    Type {
        dst: &'static str,
        off: u16,
        table: &'static [(i16, i16)],
        section: &'static str,
        colour: i8,
    },
    /// an assign target type; no table = same value
    Assign {
        dst: &'static str,
        off: u16,
        table: Option<&'static [(i16, i16)]>,
    },
    /// MkII CONTOUR SW + SELECT → Gen 3 CONTOUR_COM KNOB (0 off, 1..=3)
    ContourMerge,
}

pub(crate) struct Row {
    pub src: &'static str,
    pub off: u16,
    /// 1 byte, 2 = 2×7-bit (written as 4×4-bit), 16 = name
    pub size: u8,
    pub prm: &'static str,
    pub op: Op,
}

/// Sections of the panel whose colour types may fail to convert, in `NotSupported` order.
const SECTIONS: [&str; 6] = ["BST", "MOD", "FX", "DLY1", "DLY2", "REV"];

/// A Gen 3 patch with the sound of a MkII one. Returns the patch and the names of the
/// sections where a MkII type had no Gen 3 counterpart (e.g. "MOD").
pub fn mk2_to_gen3(mk2: &Patch) -> (Patch, Vec<&'static str>) {
    assert_eq!(mk2.model(), Model::Mk2, "mk2_to_gen3 takes a MkII patch");
    let mut out = Patch::new(Model::Gen3);
    // per section and colour: a type was substituted
    let mut unsupported = [[false; 3]; 6];
    let put = |out: &mut Patch, key: &str, off: u16, bytes: &[u8]| {
        if let Some(i) = Model::Gen3.block_index(key) {
            let mut b = out.block(i).to_vec();
            let o = off as usize;
            if o + bytes.len() <= b.len() {
                b[o..o + bytes.len()].copy_from_slice(bytes);
                out.set_block(i, &b);
            }
        }
    };
    for (bi, bd) in Model::Mk2.blocks().iter().enumerate() {
        let src = mk2.block(bi);
        // GAIN comes from the panel knob position (Status KNOB_POS_GAIN, 0..100), not from
        // PREAMP_A_GAIN (0..120): BTS's choice, kept
        for r in ROWS.iter().filter(|r| r.src == bd.key) {
            let o = r.off as usize;
            let bytes: Vec<u8> = match r.size {
                16 if o + 16 <= src.len() => src[o..o + 16].to_vec(),
                2 if o + 2 <= src.len() => {
                    let v = ((src[o] as i16) << 7) | src[o + 1] as i16;
                    crate::map::ParamDef {
                        kind: ParamKind::N4,
                        ..NIBBLES
                    }
                    .encode(v)
                }
                1 if o < src.len() => vec![src[o]],
                _ => continue,
            };
            match r.op {
                Op::Same { dst, off } => put(&mut out, dst, off, &bytes),
                Op::AllColours { fam, first, off } => {
                    for c in 0..3 {
                        put(&mut out, &format!("{fam}({})", first + c), off, &bytes);
                    }
                }
                Op::Type {
                    dst,
                    off,
                    table,
                    section,
                    colour,
                } => {
                    let Some(&(_, to)) = table.iter().find(|(from, _)| *from == bytes[0] as i16)
                    else {
                        continue;
                    };
                    let to = if to >= 0 {
                        to
                    } else {
                        let s = SECTIONS.iter().position(|x| *x == section);
                        match (s, colour) {
                            (Some(s), 0..=2) => unsupported[s][colour as usize] = true,
                            _ => continue, // AMP: every MkII model has a Gen 3 type
                        }
                        // MID BOOST, CHORUS, DIGITAL, PLATE
                        if matches!(section, "MOD" | "FX") {
                            23
                        } else {
                            0
                        }
                    };
                    put(&mut out, dst, off, &[to as u8]);
                }
                Op::Assign { dst, off, table } => {
                    let v = match table {
                        None => bytes[0] as i16,
                        Some(t) => match t.iter().find(|(from, _)| *from == bytes[0] as i16) {
                            Some(&(_, to)) if to >= 0 => to,
                            // only the delay table has a hole: back to PRESET
                            Some(_) => 0,
                            None => continue,
                        },
                    };
                    put(&mut out, dst, off, &[v as u8]);
                }
                Op::ContourMerge => {
                    let (sw, sel) = (
                        src.get(0x56).copied().unwrap_or(0),
                        src.get(0x57).copied().unwrap_or(0),
                    );
                    put(
                        &mut out,
                        "CONTOUR_COM",
                        0,
                        &[if sw == 0 { 0 } else { sel + 1 }],
                    );
                }
            }
        }
    }
    // A substituted type on the selected colour would sound wrong: switch that section off.
    let colour = |out: &Patch, i: usize| {
        out.block_by_key("COLOR")
            .map_or(0, |b| b[i].min(2) as usize)
    };
    // (section in SECTIONS, COLOR byte, SW byte): BOOSTER, MOD, FX, DELAY, REVERB
    for (s, ci, swi) in [(0, 0, 0), (1, 1, 1), (2, 2, 2), (3, 3, 3), (5, 4, 5)] {
        if unsupported[s][colour(&out, ci)] {
            put(&mut out, "SW", swi as u16, &[0]);
        }
    }
    // DELAY 2 without a Gen 3 type: that colour's reverb runs alone (LAYER MODE = REVERB)
    for c in 0..3 {
        if unsupported[4][c] {
            put(&mut out, &format!("REVERB({})", c + 1), 1, &[2]);
        }
    }
    let lost = SECTIONS
        .iter()
        .zip(unsupported)
        .filter(|(_, u)| u.iter().any(|x| *x))
        .map(|(s, _)| section_label(s))
        .collect();
    (out, lost)
}

fn section_label(s: &str) -> &'static str {
    match s {
        "BST" => "BOOSTER",
        "MOD" => "MOD",
        "FX" => "FX",
        "DLY1" => "DELAY",
        "DLY2" => "DELAY 2",
        _ => "REVERB",
    }
}

/// Template for encoding a 4×4-bit value.
const NIBBLES: crate::map::ParamDef = crate::map::ParamDef {
    name: "",
    idx: 0,
    off: 0,
    kind: ParamKind::N4,
    ofs: 0,
    init: 0,
    prm: "",
    min: 0,
    max: 0x7fff,
    labels: &[],
};

/// MkII parameter id → the Gen 3 parameter it converts to (first colour for per-colour blocks).
pub fn gen3_equivalent(mk2_prm: &str) -> Option<&'static str> {
    equivalents().0.get(mk2_prm).copied()
}

/// Gen 3 parameter id → the MkII parameter that converts to it.
pub fn mk2_equivalent(gen3_prm: &str) -> Option<&'static str> {
    equivalents().1.get(gen3_prm).copied()
}

type Maps = (
    HashMap<&'static str, &'static str>,
    HashMap<&'static str, &'static str>,
);

fn equivalents() -> &'static Maps {
    static M: OnceLock<Maps> = OnceLock::new();
    M.get_or_init(|| {
        let (mut to3, mut to2) = (HashMap::new(), HashMap::new());
        for r in ROWS.iter().filter(|r| !r.prm.is_empty()) {
            let (key, off) = match r.op {
                Op::Same { dst, off } | Op::Type { dst, off, .. } => (dst.to_string(), off),
                Op::AllColours { fam, first, off } => (format!("{fam}({first})"), off),
                _ => continue,
            };
            let Some(b) = Model::Gen3
                .block_index(&key)
                .map(|i| &Model::Gen3.blocks()[i])
            else {
                continue;
            };
            let Some(p) = b.params.iter().find(|p| p.off == off) else {
                continue;
            };
            to3.entry(r.prm).or_insert(p.prm);
            to2.entry(p.prm).or_insert(r.prm);
        }
        (to3, to2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Key, ParamRef};

    fn mk2(block: &str, prm: &'static str) -> ParamRef {
        ParamRef::find(block, Key::Prm(prm)).unwrap()
    }
    fn g3(block: &str, prm: &'static str) -> ParamRef {
        ParamRef::find_in(Model::Gen3, block, Key::Prm(prm)).unwrap()
    }

    #[test]
    fn a_mkii_tone_keeps_its_settings() {
        let mut p = Patch::default();
        p.set_name("Converted");
        p.set(mk2("Status", "PRM_KNOB_POS_GAIN"), 77);
        p.set(mk2("Patch_0", "PRM_PREAMP_A_TYPE"), 24); // LEAD
        p.set(mk2("Delay(1)", "PRM_DLY_COMMON_DLY_TIME"), 1234);
        p.set(mk2("Patch_1", "PRM_REVERB_EFFECT_LEVEL"), 41);
        let (g, lost) = mk2_to_gen3(&p);
        assert_eq!(g.model(), Model::Gen3);
        assert_eq!(g.name(), "Converted");
        assert_eq!(g.get(g3("AMP", "PRMID_PATCH_AMP_GAIN")), 77);
        assert_eq!(g.summary().amp, "LEAD");
        // 2×7-bit time becomes 4×4-bit, in all three DELAY colours
        for c in 1..=3 {
            assert_eq!(
                g.get(g3(&format!("DELAY({c})"), "PRMID_PATCH_DELAY_TIME")),
                1234
            );
        }
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn a_type_the_gen3_lacks_turns_its_section_off() {
        let mut p = Patch::default();
        let mod_sw = mk2("Fx(1)", "PRM_FX1_SW");
        p.set(mod_sw, 1);
        // MkII MOD type 5 has no Gen 3 counterpart (ap146 notSupportedConv); put it on every colour
        let rb = Model::Mk2.block_index("Patch_2").unwrap();
        let mut b = p.block(rb).to_vec();
        b[7..10].copy_from_slice(&[5, 5, 5]);
        p.set_block(rb, &b);
        let (g, lost) = mk2_to_gen3(&p);
        assert_eq!(lost, ["MOD"]);
        assert_eq!(
            g.get(g3("FX(1)", "PRMID_PATCH_FX_TYPE")),
            23,
            "CHORUS stands in"
        );
        assert_eq!(g.get(g3("SW", "PRMID_PATCH_SW_MOD_SW")), 0);
    }

    #[test]
    fn equivalents_both_ways() {
        assert_eq!(
            gen3_equivalent("PRM_DLY_COMMON_DLY_TIME"),
            Some("PRMID_PATCH_DELAY_TIME")
        );
        assert_eq!(
            gen3_equivalent("PRM_EQ_LOW_CUT"),
            Some("PRMID_PATCH_EQ_PEQ_LOW_CUT")
        );
        assert_eq!(
            mk2_equivalent("PRMID_PATCH_REVERB_TIME"),
            Some("PRM_REVERB_TIME")
        );
        assert_eq!(
            mk2_equivalent("PRMID_PATCH_AMP_TYPE"),
            Some("PRM_PREAMP_A_TYPE")
        );
    }
}
