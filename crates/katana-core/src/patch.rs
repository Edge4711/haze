//! A complete patch: raw bytes of every block of its model, in `Model::blocks()` order
//! (31 blocks on the MkII, 80 on the Gen 3).

use crate::map::{amp_name, BlockDef, ParamRef};
use crate::model::Model;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Patch {
    model: Model,
    blocks: Vec<Vec<u8>>,
}

/// Indices into the MkII `PATCH_BLOCKS` for the blocks the UI touches constantly.
pub mod blk {
    pub const NAME: usize = 0;
    pub const PATCH_0: usize = 1;
    pub const FX1: usize = 3;
    pub const FX2: usize = 4;
    pub const DELAY1: usize = 5;
    pub const DELAY2: usize = 6;
    pub const PATCH_1: usize = 7;
    pub const STATUS: usize = 9;
}

/// LED colour of an effect section on the amp panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Led {
    Off,
    Green,
    Red,
    Yellow,
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub name: String,
    pub amp: String,
    pub gain: i16,
    pub volume: i16,
    /// booster, mod, fx, delay, reverb
    pub leds: [Led; 5],
    pub fx_names: [String; 5],
}

impl Default for Patch {
    /// A fresh MkII patch.
    fn default() -> Self {
        Patch::new(Model::Mk2)
    }
}

impl Patch {
    /// Every parameter at its BTS init value.
    pub fn new(model: Model) -> Self {
        let blocks = model
            .blocks()
            .iter()
            .map(|b| {
                let mut v = vec![0u8; b.len];
                for p in b.params {
                    match p.kind {
                        crate::map::ParamKind::Text => {
                            v[..16].copy_from_slice(model.default_name());
                        }
                        _ => {
                            let enc = p.encode(p.init);
                            v[p.off as usize..p.off as usize + enc.len()].copy_from_slice(&enc);
                        }
                    }
                }
                v
            })
            .collect();
        Patch { model, blocks }
    }

    pub fn model(&self) -> Model {
        self.model
    }

    pub fn defs(&self) -> &'static [BlockDef] {
        self.model.blocks()
    }

    /// Block by key (`"AMP"`, `"Patch_0"`), if this model has it.
    pub fn block_by_key(&self, key: &str) -> Option<&[u8]> {
        self.model
            .block_index(key)
            .map(|i| self.blocks[i].as_slice())
    }

    pub fn block(&self, i: usize) -> &[u8] {
        &self.blocks[i]
    }

    /// Replace a block's bytes (length-checked; shorter input is zero-padded).
    pub fn set_block(&mut self, i: usize, data: &[u8]) {
        let b = &mut self.blocks[i];
        let n = data.len().min(b.len());
        b[..n].copy_from_slice(&data[..n]);
    }

    /// Write bytes at a linear address relative to the patch base (as reported by the amp).
    /// Returns true if any block was touched.
    pub fn apply_rel(&mut self, rel: u32, data: &[u8]) -> bool {
        let mut hit = false;
        for (i, b) in self.model.blocks().iter().enumerate() {
            let start = b.addr;
            let end = start + b.len as u32;
            let (ds, de) = (rel, rel + data.len() as u32);
            let (s, e) = (ds.max(start), de.min(end));
            if s < e {
                let dst = &mut self.blocks[i][(s - start) as usize..(e - start) as usize];
                dst.copy_from_slice(&data[(s - ds) as usize..(e - ds) as usize]);
                hit = true;
            }
        }
        hit
    }

    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.blocks[blk::NAME])
            .trim_end()
            .to_string()
    }

    pub fn set_name(&mut self, name: &str) {
        let mut n = [b' '; 16];
        for (i, c) in name
            .chars()
            .filter(|c| (' '..='}').contains(c))
            .take(16)
            .enumerate()
        {
            n[i] = c as u8;
        }
        self.blocks[blk::NAME].copy_from_slice(&n);
    }

    pub fn get(&self, r: ParamRef) -> i16 {
        debug_assert_eq!(
            r.model, self.model,
            "{} read from a {:?} patch",
            r.param.prm, self.model
        );
        let o = r.param.off as usize;
        r.param
            .decode(&self.blocks[r.block][o..o + r.param.width()])
    }

    /// Set a value; returns (relative address, encoded bytes) for sending to the amp.
    pub fn set(&mut self, r: ParamRef, v: i16) -> (u32, Vec<u8>) {
        debug_assert_eq!(
            r.model, self.model,
            "{} written to a {:?} patch",
            r.param.prm, self.model
        );
        let enc = r.param.encode(v);
        let o = r.param.off as usize;
        self.blocks[r.block][o..o + enc.len()].copy_from_slice(&enc);
        (r.rel_addr(), enc)
    }

    fn raw(&self, b: usize, off: usize) -> i16 {
        self.blocks[b][off] as i16
    }

    pub fn summary(&self) -> Summary {
        match self.model {
            Model::Mk2 => self.summary_mk2(),
            Model::Gen3 => self.summary_gen3(),
        }
    }

    /// AMP TYPE value: a MkII preamp model (0..=32) or a Gen 3 type (0..=5).
    pub fn amp_type(&self) -> i16 {
        match self.model {
            Model::Mk2 => self.raw(blk::PATCH_0, 0x11),
            Model::Gen3 => self.block_by_key("AMP").map_or(1, |b| b[7] as i16),
        }
    }

    /// Panel amp family (0 ACOUSTIC, 1 CLEAN, 2 CRUNCH, 3 LEAD, 4 BROWN, 5 PUSHED — Gen 3 only)
    /// and whether VARIATION is on. None for MkII models off the panel.
    pub fn amp_family(&self) -> Option<(usize, bool)> {
        match self.model {
            Model::Mk2 => crate::map::amp_family(self.amp_type()),
            Model::Gen3 => {
                let f = GEN3_AMP_FAMILY.iter().position(|&t| t == self.amp_type())?;
                Some((f, self.block_by_key("AMP").is_some_and(|b| b[9] != 0)))
            }
        }
    }

    /// Value of a parameter found by block key and BTS id (0 when this model lacks it).
    pub fn value(&self, block: &str, prm: &str) -> i16 {
        ParamRef::find_in(self.model, block, crate::map::Key::Prm(leak(prm)))
            .map(|r| self.get(r))
            .unwrap_or(0)
    }

    /// Gen 3: one switch and one colour (0..=2 → green/red/yellow) per section, and each colour
    /// has its own block (BOOSTER(1..3), FX(1..3) for MOD, FX(4..6) for FX, DELAY(1..3), REVERB(1..3)).
    fn summary_gen3(&self) -> Summary {
        let b = |k: &str| self.block_by_key(k).unwrap_or(&[]);
        let at = |k: &str, o: usize| b(k).get(o).copied().unwrap_or(0) as i16;
        let colour = |i: usize| at("COLOR", i).clamp(0, 2) as usize;
        // booster, mod, fx, delay, reverb → SW offset and the block holding the TYPE
        let sec: [(usize, String); 5] = [
            (0, format!("BOOSTER({})", colour(0) + 1)),
            (1, format!("FX({})", colour(1) + 1)),
            (2, format!("FX({})", colour(2) + 4)),
            (3, format!("DELAY({})", colour(3) + 1)),
            (5, format!("REVERB({})", colour(4) + 1)),
        ];
        let mut leds = [Led::Off; 5];
        let fx_names = std::array::from_fn(|i| {
            let (sw, key) = &sec[i];
            leds[i] = if at("SW", *sw) == 0 {
                Led::Off
            } else {
                [Led::Green, Led::Red, Led::Yellow][colour(i)]
            };
            let d = self.model.block_index(key).map(|x| &self.model.blocks()[x]);
            d.and_then(|d| d.params.first())
                .and_then(|p| p.label(at(key, 0)))
                .unwrap_or("")
                .to_string()
        });
        let amp = ParamRef::find_in(
            self.model,
            "AMP",
            crate::map::Key::Prm("PRMID_PATCH_AMP_TYPE"),
        );
        let mut amp = amp
            .and_then(|r| r.param.label(self.get(r)))
            .unwrap_or("?")
            .to_string();
        if at("AMP", 9) != 0 {
            amp.push_str(" VARIATION");
        }
        Summary {
            name: self.name(),
            amp,
            gain: at("AMP", 0),
            volume: at("AMP", 1),
            leds,
            fx_names,
        }
    }

    fn summary_mk2(&self) -> Summary {
        let led = |x: i16| match x {
            1 => Led::Green,
            2 => Led::Red,
            3 => Led::Yellow,
            _ => Led::Off,
        };
        let st = blk::STATUS;
        let on = |b: usize, off: usize| self.raw(b, off) != 0;
        // Status LED state is what the panel shows; mask with the block's real SW.
        let sw = [
            on(blk::PATCH_0, 0),
            on(blk::FX1, 0),
            on(blk::FX2, 0),
            on(blk::DELAY1, 0),
            on(blk::PATCH_1, 0),
        ];
        let mut leds = [Led::Off; 5];
        for i in 0..5 {
            let l = led(self.raw(st, 13 + i));
            leds[i] = if sw[i] {
                if l == Led::Off {
                    Led::Green
                } else {
                    l
                }
            } else {
                Led::Off
            };
        }
        let lab = |b: usize, idx: u16, v: i16| {
            self.defs()[b]
                .params
                .iter()
                .find(|p| p.idx == idx)
                .and_then(|p| p.label(v))
                .unwrap_or("")
                .to_string()
        };
        let fx_names = [
            lab(blk::PATCH_0, 1, self.raw(blk::PATCH_0, 1)),
            lab(blk::FX1, 1, self.raw(blk::FX1, 1)),
            lab(blk::FX2, 1, self.raw(blk::FX2, 1)),
            lab(blk::DELAY1, 1, self.raw(blk::DELAY1, 1)),
            lab(blk::PATCH_1, 1, self.raw(blk::PATCH_1, 1)),
        ];
        Summary {
            name: self.name(),
            amp: amp_name(self.raw(blk::PATCH_0, 0x11)),
            gain: self.raw(blk::PATCH_0, 0x12),
            volume: self.raw(blk::PATCH_0, 0x18),
            leds,
            fx_names,
        }
    }

    /// Same model and same bytes in every block the amp lets an editor write (Gen 3 read-only
    /// blocks hold where the physical knobs are, not part of the tone).
    pub fn same_sound(&self, other: &Patch) -> bool {
        self.model == other.model
            && (0..self.blocks.len())
                .all(|i| self.model.read_only(i) || self.blocks[i] == other.blocks[i])
    }

    /// Stable content id (FNV-1a 64 over all blocks but the Gen 3 read-only knob positions).
    pub fn content_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for (i, b) in self.blocks.iter().enumerate() {
            if self.model.read_only(i) {
                continue;
            }
            for &x in b {
                h ^= x as u64;
                h = h.wrapping_mul(0x100_0000_01b3);
            }
        }
        h
    }

    /// DT1 messages that load this patch into an area (`base` = the model's temp patch or
    /// user_patch(n)). `with_status`: BTS skips the MkII Status block for the temporary area.
    /// Gen 3 read-only blocks (knob positions the amp reports) are never sent.
    pub fn dt1_messages(&self, dev: u8, base: u32, with_status: bool) -> Vec<Vec<u8>> {
        let m = self.model;
        m.blocks()
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                !m.read_only(*i) && (with_status || m != Model::Mk2 || *i != blk::STATUS)
            })
            .map(|(i, b)| m.dt1(dev, base + b.addr, &self.blocks[i]))
            .collect()
    }

    /// Iterate (block key, bytes).
    pub fn iter_blocks(&self) -> impl Iterator<Item = (&'static str, &[u8])> {
        self.defs()
            .iter()
            .zip(self.blocks.iter())
            .map(|(d, b)| (d.key, b.as_slice()))
    }
}

/// Gen 3 AMP TYPE value of each panel family index (see [`Patch::amp_family`]).
pub const GEN3_AMP_FAMILY: [i16; 6] = [0, 1, 3, 4, 5, 2];

/// `Key::Prm` wants a static id; ids are a closed set, so look it up instead of leaking.
fn leak(prm: &str) -> &'static str {
    Model::ALL
        .iter()
        .flat_map(|m| m.blocks())
        .flat_map(|b| b.params)
        .find(|p| p.prm == prm)
        .map(|p| p.prm)
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Key;

    #[test]
    fn default_and_set() {
        let mut p = Patch::default();
        assert_eq!(p.name(), "KATANA Mk2");
        let gain = ParamRef::find("Patch_0", Key::Prm("PRM_PREAMP_A_GAIN")).unwrap();
        assert_eq!(p.get(gain), 60);
        let (addr, bytes) = p.set(gain, 99);
        assert_eq!(addr, crate::sysex::lin(0x22));
        assert_eq!(bytes, vec![99]);
        let dt = ParamRef::find("Delay(1)", Key::Prm("PRM_DLY_COMMON_DLY_TIME")).unwrap();
        p.set(dt, 1500);
        assert_eq!(p.get(dt), 1500);
    }

    #[test]
    fn gen3_patch() {
        let mut p = Patch::new(Model::Gen3);
        assert_eq!(p.name(), "KATANA");
        assert_eq!(p.iter_blocks().count(), 80);
        let ty = ParamRef::find_in(Model::Gen3, "AMP", Key::Prm("PRMID_PATCH_AMP_TYPE")).unwrap();
        assert_eq!(p.summary().amp, "CLEAN");
        // TYPE knob report from the capture: 20 00 06 07
        assert_eq!(p.set(ty, 4).0, crate::sysex::lin(0x0607));
        assert!(p.apply_rel(crate::sysex::lin(0x0802), &[1])); // FX SW on
        assert!(p.apply_rel(crate::sysex::lin(0x0402), &[2])); // FX colour yellow → FX(6)
        assert!(p.apply_rel(crate::sysex::lin(0x1A00), &[3])); // FX(6) TYPE = COMP
        let s = p.summary();
        assert_eq!(s.amp, "LEAD");
        assert_eq!(s.leds[2], Led::Yellow);
        assert_eq!(s.fx_names[2], "COMP");
        assert_eq!(s.leds[0], Led::Off);
        // load messages: Gen 3 framing, no read-only knob blocks
        let msgs = p.dt1_messages(0x10, Model::Gen3.temp_patch(), true);
        assert_eq!(msgs.len(), 78);
        assert!(msgs.iter().all(|m| m[3..6] == [0x01, 0x05, 0x07]));
        assert_eq!(p.value("AMP", "PRMID_PATCH_AMP_TYPE"), 4);
        assert_eq!(p.amp_family(), Some((3, false)));
        p.set(ty, 2);
        assert_eq!(p.amp_family(), Some((5, false)), "PUSHED");
        assert_eq!(Patch::default().amp_family(), Some((1, false)));
    }

    #[test]
    fn apply_rel_spans_blocks() {
        let mut p = Patch::default();
        assert!(p.apply_rel(0, b"Hello"));
        assert_eq!(p.name(), "HelloA Mk2");
    }
}
