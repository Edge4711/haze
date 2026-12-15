//! Amp generations Haze speaks to. Everything that differs on the wire between them lives here:
//! model id, address map, where the edit buffer and the stored patches sit, the `.tsl` dialect.
//!
//! KATANA Gen 3 facts come from BOSS Tone Studio for KATANA Gen 3 (address map 20231228) and a
//! USB capture of it talking to a KATANA-100 GEN 3, fw 1.07 (issue #1).

use crate::map::{BlockDef, GEN3_PATCH_BLOCKS, PATCH_BLOCKS};
use crate::sysex::{self, lin, Identity};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Model {
    #[default]
    Mk2,
    Gen3,
}

impl Model {
    pub const ALL: [Model; 2] = [Model::Mk2, Model::Gen3];

    /// The model behind an Identity Reply: family `33 xx` is the MkII, `07 05` the Gen 3.
    pub fn from_identity(i: &Identity) -> Option<Model> {
        if i.family[0] == 0x33 {
            Some(Model::Mk2)
        } else if i.family == sysex::GEN3_FAMILY {
            Some(Model::Gen3)
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Model::Mk2 => "KATANA MkII",
            Model::Gen3 => "KATANA Gen 3",
        }
    }

    pub fn model_id(self) -> &'static [u8] {
        match self {
            Model::Mk2 => &sysex::MODEL_ID,
            Model::Gen3 => &sysex::GEN3_MODEL_ID,
        }
    }

    /// Patch blocks, in the order a [`crate::Patch`] of this model stores them.
    pub fn blocks(self) -> &'static [BlockDef] {
        match self {
            Model::Mk2 => PATCH_BLOCKS,
            Model::Gen3 => GEN3_PATCH_BLOCKS,
        }
    }

    pub fn block_index(self, key: &str) -> Option<usize> {
        self.blocks().iter().position(|b| b.key == key)
    }

    /// Edit buffer: what the amp is playing right now.
    pub fn temp_patch(self) -> u32 {
        match self {
            Model::Mk2 => sysex::TEMP_PATCH,
            Model::Gen3 => lin(0x2000_0000),
        }
    }

    /// Size of the address range the edit buffer's blocks fall into (for telling knob reports
    /// from other traffic).
    pub fn temp_span(self) -> u32 {
        match self {
            Model::Mk2 => lin(0x0001_0000),
            Model::Gen3 => lin(0x0002_0000),
        }
    }

    /// Stored patch of a slot: 0 = PANEL, 1..=4 = A:CH1-4, 5..=8 = B:CH1-4. On the Gen 3 these
    /// are PATCH(1)..PATCH(9); PATCH(10) is BTS's preview area and is left alone.
    pub fn user_patch(self, slot: u8) -> u32 {
        match self {
            Model::Mk2 => sysex::user_patch(slot),
            Model::Gen3 => lin(0x2000_0000) + (slot as u32 + 1) * lin(0x0010_0000),
        }
    }

    pub fn slot_count(self) -> u8 {
        sysex::SLOT_COUNT
    }

    pub fn slot_label(self, slot: u8) -> &'static str {
        sysex::SLOT_LABELS
            .get(slot as usize)
            .copied()
            .unwrap_or("?")
    }

    /// Address of the amp's current patch number (2 bytes).
    pub fn current_patch_number(self) -> u32 {
        match self {
            Model::Mk2 => sysex::CURRENT_PATCH_NUMBER,
            Model::Gen3 => lin(0x0000_0000),
        }
    }

    /// Slot from the 2 bytes at [`Self::current_patch_number`]: MkII 2×7-bit, Gen 3 2×4-bit.
    pub fn decode_patch_number(self, d: &[u8]) -> Option<u8> {
        let (&hi, &lo) = (d.first()?, d.get(1)?);
        Some(match self {
            Model::Mk2 => (hi << 7) | lo,
            Model::Gen3 => (hi << 4) | lo,
        })
    }

    /// Blocks never sent to the amp: the Gen 3 reports knob positions in `…_READONLY` blocks.
    pub fn read_only(self, block: usize) -> bool {
        self.blocks()[block].key.ends_with("_READONLY")
    }

    /// Name a fresh patch gets.
    pub fn default_name(self) -> &'static [u8; 16] {
        match self {
            Model::Mk2 => b"KATANA Mk2      ",
            Model::Gen3 => b"KATANA          ",
        }
    }

    /// `.tsl` dialect: (device, formatRev, paramSet key prefix).
    pub fn tsl(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Model::Mk2 => ("KATANA MkII", "0002", "UserPatch"),
            Model::Gen3 => ("KATANA Gen3", "0000", "PATCH"),
        }
    }

    /// Model of a `.tsl` from its `device` field.
    pub fn from_tsl_device(device: &str) -> Option<Model> {
        let d = device.to_ascii_uppercase().replace(' ', "");
        if d.contains("GEN3") {
            Some(Model::Gen3)
        } else if d.contains("MKII") || d.contains("MK2") {
            Some(Model::Mk2)
        } else {
            None
        }
    }

    pub fn dt1(self, dev: u8, addr: u32, data: &[u8]) -> Vec<u8> {
        sysex::dt1_model(self.model_id(), dev, addr, data)
    }

    pub fn rq1(self, dev: u8, addr: u32, size: u32) -> Vec<u8> {
        sysex::rq1_model(self.model_id(), dev, addr, size)
    }

    pub fn parse_dt1(self, msg: &[u8]) -> Option<sysex::Dt1> {
        sysex::parse_dt1_model(self.model_id(), msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(a: u32) -> [u8; 4] {
        sysex::addr_bytes(a)
    }

    #[test]
    fn gen3_areas_sit_where_bts_reads_them() {
        let g = Model::Gen3;
        assert_eq!(wire(g.temp_patch()), [0x20, 0, 0, 0]);
        // PANEL is PATCH(1) "KATANA", B4 PATCH(9) "Bite Lead" in the capture
        assert_eq!(wire(g.user_patch(0)), [0x20, 0x10, 0, 0]);
        assert_eq!(wire(g.user_patch(6)), [0x20, 0x70, 0, 0]);
        assert_eq!(wire(g.user_patch(7)), [0x21, 0x00, 0, 0]);
        assert_eq!(wire(g.user_patch(8)), [0x21, 0x10, 0, 0]);
        assert_eq!(wire(g.current_patch_number()), [0, 0, 0, 0]);
        assert_eq!(g.decode_patch_number(&[0, 9]), Some(9));
        assert_eq!(Model::Mk2.decode_patch_number(&[0, 4]), Some(4));
        // the edit buffer's last block lies inside the span
        let last = g
            .blocks()
            .iter()
            .map(|b| b.addr + b.len as u32)
            .max()
            .unwrap();
        assert!(last <= g.temp_span());
        let last = Model::Mk2
            .blocks()
            .iter()
            .map(|b| b.addr + b.len as u32)
            .max()
            .unwrap();
        assert!(last <= Model::Mk2.temp_span());
    }

    #[test]
    fn identity_picks_the_model() {
        let id = |family| Identity {
            dev: 0x10,
            family,
            number: [0, 0],
            version: [0; 4],
        };
        assert_eq!(Model::from_identity(&id([0x33, 0x03])), Some(Model::Mk2));
        assert_eq!(Model::from_identity(&id([0x07, 0x05])), Some(Model::Gen3));
        assert_eq!(Model::from_identity(&id([0x5A, 0x04])), None);
    }

    #[test]
    fn framing_follows_the_model() {
        assert_eq!(
            Model::Mk2.dt1(0, sysex::TEMP_PATCH, b"x"),
            sysex::dt1(0, sysex::TEMP_PATCH, b"x")
        );
        let m = Model::Gen3.dt1(0x10, lin(0x2000_0602), &[0x32]);
        assert_eq!(
            m,
            [0xF0, 0x41, 0x10, 0x01, 0x05, 0x07, 0x12, 0x20, 0x00, 0x06, 0x02, 0x32, 0x26, 0xF7]
        );
        assert_eq!(Model::Gen3.parse_dt1(&m).unwrap().data, [0x32]);
        assert_eq!(Model::Mk2.parse_dt1(&m), None);
    }

    #[test]
    fn read_only_blocks() {
        let g = Model::Gen3;
        let ro: Vec<_> = (0..g.blocks().len())
            .filter(|&i| g.read_only(i))
            .map(|i| g.blocks()[i].key)
            .collect();
        assert_eq!(
            ro,
            ["PATCH_KNOB_READONLY", "PATCH_KNOB_SOLO_DELAY_READONLY"]
        );
        assert!((0..Model::Mk2.blocks().len()).all(|i| !Model::Mk2.read_only(i)));
    }
}
