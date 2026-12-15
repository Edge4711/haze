//! Editor model: amp-head knobs, pedal (chain node) definitions and inspector sections.
//! Everything is resolved against the generated parameter map once, at startup.

use katana_core::chain::Node;
use katana_core::map::{fx_group_types, Key, ParamDef, ParamRef};
use katana_core::patch::{blk, Patch};
use katana_core::Model;
use slint::Color;

pub struct KnobDef {
    pub label: &'static str,
    pub r: ParamRef,
}

/// A parameter range of one block shown in the inspector.
#[derive(Clone)]
pub struct Section {
    pub name: &'static str,
    pub block: usize,
    pub idx: std::ops::Range<u16>,
    pub filter: Filter,
    /// Gen 3: the TYPE that drives `filter` lives in another block (FX(n) for FX_DETAIL(n),
    /// PEDALFX_COM for PEDALFX). MkII sections read it from their own block.
    pub ty: Option<ParamRef>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    None,
    /// MOD/FX: only params of the current FX TYPE
    FxType,
    /// PEDAL FX: only params of the current pedal type
    PedalType,
    /// EQ: parametric bands for PARAMETRIC EQ, graphic bands for GE-10
    EqType,
}

/// Three colour slots (GREEN/RED/YELLOW) of a panel effect knob.
#[derive(Clone, Copy)]
pub struct Variant {
    /// Patch_2 offset of the GREEN type assignment (RED = +1, YELLOW = +2)
    pub asgn: usize,
    /// Patch_2 offset of the selected colour
    pub sel: usize,
    /// Status offset of the panel LED
    pub led: usize,
}

pub struct NodeDef {
    pub node: Node,
    pub title: &'static str,
    pub hue: Color,
    pub sw: Option<ParamRef>,
    pub ty: Option<ParamRef>,
    pub variant: Option<Variant>,
    /// Gen 3: a block per colour; `variant` is the MkII way (one block, a type per colour)
    pub colour: Option<Colour>,
    pub sections: Vec<Section>,
    /// preferred knobs on the pedal face (by param name), max 3; the rest is filled in
    /// from the first numeric params of the block's current type
    pub knob_names: &'static [&'static str],
}

/// Gen 3 colour switch: GREEN/RED/YELLOW each own a block. `groups` lists the three blocks of
/// every block family the node shows (FX(1..3) and FX_DETAIL(1..3) for MOD).
#[derive(Clone)]
pub struct Colour {
    pub sel: ParamRef,
    pub groups: Vec<[usize; 3]>,
}

pub struct Panel {
    pub model: Model,
    pub knobs: Vec<KnobDef>,
    pub amp_type: ParamRef,
    pub nodes: Vec<NodeDef>,
    /// MkII Patch_2: chain order and colour memory. The Gen 3 has neither.
    pub routing_block: Option<usize>,
}

fn p(block: &str, prm: &'static str) -> ParamRef {
    ParamRef::find(block, Key::Prm(prm))
        .unwrap_or_else(|| panic!("param {block}/{prm} missing from map"))
}
fn bi(k: &str) -> usize {
    Model::Mk2.block_index(k).unwrap()
}
fn sec(name: &'static str, block: &str, idx: std::ops::Range<u16>, filter: Filter) -> Section {
    Section {
        name,
        block: bi(block),
        idx,
        filter,
        ty: None,
    }
}
fn g3p(block: &str, name: &str) -> ParamRef {
    let b = g3b(block);
    let param = Model::Gen3.blocks()[b]
        .params
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("param {block}/{name} missing from the Gen 3 map"));
    ParamRef {
        model: Model::Gen3,
        block: b,
        param,
    }
}
fn g3b(k: &str) -> usize {
    Model::Gen3
        .block_index(k)
        .unwrap_or_else(|| panic!("block {k} missing from the Gen 3 map"))
}
fn g3sec(name: &'static str, block: &str, filter: Filter, ty: Option<ParamRef>) -> Section {
    Section {
        name,
        block: g3b(block),
        idx: 0..999,
        filter,
        ty,
    }
}
/// The three colour blocks `<fam>(first)..(first+2)`.
fn g3fam(fam: &str, first: usize) -> [usize; 3] {
    std::array::from_fn(|i| g3b(&format!("{fam}({})", first + i)))
}
fn g3colour(sel: &str, fams: &[(&str, usize)]) -> Option<Colour> {
    Some(Colour {
        sel: g3p("COLOR", sel),
        groups: fams.iter().map(|(f, i)| g3fam(f, *i)).collect(),
    })
}
const fn rgb(c: u32) -> Color {
    Color::from_argb_u8(255, (c >> 16) as u8, (c >> 8) as u8, c as u8)
}

impl Panel {
    pub fn for_model(m: Model) -> Panel {
        match m {
            Model::Mk2 => Panel::new(),
            Model::Gen3 => Panel::gen3(),
        }
    }

    /// KATANA Gen 3 (BTS for KATANA Gen 3 layout): same pedals as the MkII, but each panel
    /// colour is a block of its own and DELAY 2 has its own switch.
    pub fn gen3() -> Panel {
        let knobs = ["GAIN", "BASS", "MIDDLE", "TREBLE", "PRESENCE", "VOLUME"]
            .iter()
            .map(|&n| KnobDef {
                label: n,
                r: g3p("AMP", n),
            })
            .collect();
        use Node::*;
        let fx_ty = |first: usize| Some(g3p(&format!("FX({first})"), "TYPE"));
        let nodes = vec![
            NodeDef {
                node: Ns,
                title: "GATE",
                hue: rgb(0x5d6166),
                sw: Some(g3p("NS", "SW")),
                ty: None,
                variant: None,
                colour: None,
                sections: vec![g3sec("NOISE SUPPRESSOR", "NS", Filter::None, None)],
                knob_names: &["THRESHOLD", "RELEASE"],
            },
            NodeDef {
                node: PedalFx,
                title: "PEDAL FX",
                hue: rgb(0xa8322f),
                sw: Some(g3p("PEDALFX_COM", "SW")),
                ty: Some(g3p("PEDALFX_COM", "TYPE")),
                variant: None,
                colour: None,
                sections: vec![
                    g3sec(
                        "PEDAL FX",
                        "PEDALFX",
                        Filter::PedalType,
                        Some(g3p("PEDALFX_COM", "TYPE")),
                    ),
                    g3sec("POSITION", "PEDALFX_COM", Filter::None, None),
                ],
                knob_names: &["PEDAL POS", "PEDAL POSITION", "EFFECT LEVEL", "PITCH"],
            },
            NodeDef {
                node: Booster,
                title: "BOOSTER",
                hue: rgb(0xdaa543),
                sw: Some(g3p("SW", "BOOSTER SW")),
                ty: Some(g3p("BOOSTER(1)", "TYPE")),
                variant: None,
                colour: g3colour("BOOSTER COLOR", &[("BOOSTER", 1)]),
                sections: vec![g3sec("BOOSTER", "BOOSTER(1)", Filter::None, None)],
                knob_names: &["DRIVE", "TONE", "EFFECT LEVEL"],
            },
            NodeDef {
                node: Mod,
                title: "MOD",
                hue: rgb(0x416c58),
                sw: Some(g3p("SW", "MOD SW")),
                ty: fx_ty(1),
                variant: None,
                colour: g3colour("MOD COLOR", &[("FX", 1), ("FX_DETAIL", 1)]),
                sections: vec![g3sec("MOD", "FX_DETAIL(1)", Filter::FxType, fx_ty(1))],
                knob_names: &[],
            },
            NodeDef {
                node: Eq,
                title: "EQ",
                hue: rgb(0xb9b2a4),
                sw: Some(g3p("EQ_EACH(1)", "SW")),
                ty: Some(g3p("EQ_EACH(1)", "TYPE")),
                variant: None,
                colour: None,
                sections: vec![
                    g3sec(
                        "EQ",
                        "EQ_PEQ(1)",
                        Filter::EqType,
                        Some(g3p("EQ_EACH(1)", "TYPE")),
                    ),
                    g3sec(
                        "GE-10",
                        "EQ_GE10(1)",
                        Filter::EqType,
                        Some(g3p("EQ_EACH(1)", "TYPE")),
                    ),
                    g3sec("EQ POSITION", "EQ_EACH(1)", Filter::None, None),
                    g3sec("EQ 2", "EQ_EACH(2)", Filter::None, None),
                    g3sec(
                        "EQ 2 PARAMETRIC",
                        "EQ_PEQ(2)",
                        Filter::EqType,
                        Some(g3p("EQ_EACH(2)", "TYPE")),
                    ),
                    g3sec(
                        "EQ 2 GE-10",
                        "EQ_GE10(2)",
                        Filter::EqType,
                        Some(g3p("EQ_EACH(2)", "TYPE")),
                    ),
                ],
                knob_names: &["LOW GAIN", "HIGH GAIN", "LEVEL"],
            },
            NodeDef {
                node: Amp,
                title: "AMP",
                hue: rgb(0x1a1714),
                sw: None,
                ty: None,
                variant: None,
                colour: None,
                sections: vec![
                    g3sec("AMP", "AMP", Filter::None, None),
                    g3sec("CABINET", "OTHER", Filter::None, None),
                    g3sec("SOLO", "SOLO_COM", Filter::None, None),
                    g3sec("SOLO EQ", "SOLO_EQ", Filter::None, None),
                    g3sec("SOLO DELAY", "SOLO_DELAY", Filter::None, None),
                    g3sec("CONTOUR", "CONTOUR_COM", Filter::None, None),
                    g3sec("CONTOUR 1", "CONTOUR(1)", Filter::None, None),
                    g3sec("CONTOUR 2", "CONTOUR(2)", Filter::None, None),
                    g3sec("CONTOUR 3", "CONTOUR(3)", Filter::None, None),
                ],
                knob_names: &[],
            },
            NodeDef {
                node: SendReturn,
                title: "FX LOOP",
                hue: rgb(0x46505c),
                sw: Some(g3p("SENDRETURN", "SW")),
                ty: Some(g3p("SENDRETURN", "MODE")),
                variant: None,
                colour: None,
                sections: vec![g3sec("SEND/RETURN", "SENDRETURN", Filter::None, None)],
                knob_names: &["SEND LEVEL", "RETURN LEVEL"],
            },
            NodeDef {
                node: Fx,
                title: "FX",
                hue: rgb(0x615272),
                sw: Some(g3p("SW", "FX SW")),
                ty: fx_ty(4),
                variant: None,
                colour: g3colour("FX COLOR", &[("FX", 4), ("FX_DETAIL", 4)]),
                sections: vec![g3sec("FX", "FX_DETAIL(4)", Filter::FxType, fx_ty(4))],
                knob_names: &[],
            },
            NodeDef {
                node: Delay,
                title: "DELAY",
                hue: rgb(0xe2af55),
                sw: Some(g3p("SW", "DELAY SW")),
                ty: Some(g3p("DELAY(1)", "TYPE")),
                variant: None,
                colour: g3colour("DELAY COLOR", &[("DELAY", 1)]),
                sections: vec![g3sec("DELAY", "DELAY(1)", Filter::None, None)],
                knob_names: &["TIME", "FEEDBACK", "EFFECT LEVEL"],
            },
            NodeDef {
                // DELAY 2 follows the DELAY colour knob, on blocks DELAY(4..6)
                node: Delay2,
                title: "DELAY 2",
                hue: rgb(0x866036),
                sw: Some(g3p("SW", "DELAY2 SW")),
                ty: Some(g3p("DELAY(4)", "TYPE")),
                variant: None,
                colour: g3colour("DELAY COLOR", &[("DELAY", 4)]),
                sections: vec![g3sec("DELAY 2", "DELAY(4)", Filter::None, None)],
                knob_names: &["TIME", "FEEDBACK", "EFFECT LEVEL"],
            },
            NodeDef {
                node: Reverb,
                title: "REVERB",
                hue: rgb(0x386653),
                sw: Some(g3p("SW", "REVERB SW")),
                ty: Some(g3p("REVERB(1)", "TYPE")),
                variant: None,
                colour: g3colour("REVERB COLOR", &[("REVERB", 1)]),
                sections: vec![g3sec("REVERB", "REVERB(1)", Filter::None, None)],
                knob_names: &["TIME", "EFFECT LEVEL", "PRE DELAY"],
            },
        ];
        Panel {
            model: Model::Gen3,
            knobs,
            amp_type: g3p("AMP", "TYPE"),
            nodes,
            routing_block: None,
        }
    }

    pub fn new() -> Panel {
        let knobs = vec![
            KnobDef {
                label: "GAIN",
                r: p("Patch_0", "PRM_PREAMP_A_GAIN"),
            },
            KnobDef {
                label: "BASS",
                r: p("Patch_0", "PRM_PREAMP_A_BASS"),
            },
            KnobDef {
                label: "MIDDLE",
                r: p("Patch_0", "PRM_PREAMP_A_MIDDLE"),
            },
            KnobDef {
                label: "TREBLE",
                r: p("Patch_0", "PRM_PREAMP_A_TREBLE"),
            },
            KnobDef {
                label: "PRESENCE",
                r: p("Patch_0", "PRM_PREAMP_A_PRESENCE"),
            },
            KnobDef {
                label: "VOLUME",
                r: p("Patch_0", "PRM_PREAMP_A_LEVEL"),
            },
        ];
        use Node::*;
        let nodes = vec![
            NodeDef {
                node: Ns,
                title: "GATE",
                hue: rgb(0x5d6166),
                sw: Some(p("Patch_1", "PRM_NS1_SW")),
                ty: None,
                variant: None,
                colour: None,
                sections: vec![sec("NOISE SUPPRESSOR", "Patch_1", 34..38, Filter::None)],
                knob_names: &["THRESHOLD", "RELEASE"],
            },
            NodeDef {
                node: PedalFx,
                title: "PEDAL FX",
                hue: rgb(0xa8322f),
                sw: Some(p("Patch_1", "PRM_PEDAL_FX_SW")),
                ty: Some(p("Patch_1", "PRM_PEDAL_FX_TYPE")),
                variant: None,
                colour: None,
                sections: vec![sec("PEDAL FX", "Patch_1", 12..30, Filter::PedalType)],
                knob_names: &["PEDAL POS", "EFFECT LEVEL", "PITCH"],
            },
            NodeDef {
                node: Booster,
                title: "BOOSTER",
                hue: rgb(0xdaa543),
                sw: Some(p("Patch_0", "PRM_ODDS_SW")),
                ty: Some(p("Patch_0", "PRM_ODDS_TYPE")),
                variant: Some(Variant {
                    asgn: 4,
                    sel: 25,
                    led: 13,
                }),
                colour: None,
                sections: vec![sec("BOOSTER", "Patch_0", 0..15, Filter::None)],
                knob_names: &["DRIVE", "TONE", "EFFECT LEVEL"],
            },
            NodeDef {
                node: Mod,
                title: "MOD",
                hue: rgb(0x416c58),
                sw: Some(p("Fx(1)", "PRM_FX1_SW")),
                ty: Some(p("Fx(1)", "PRM_FX1_FXTYPE")),
                variant: Some(Variant {
                    asgn: 7,
                    sel: 26,
                    led: 14,
                }),
                colour: None,
                sections: vec![sec("MOD", "Fx(1)", 0..999, Filter::FxType)],
                knob_names: &[],
            },
            NodeDef {
                node: Eq,
                title: "EQ",
                hue: rgb(0xb9b2a4),
                sw: Some(p("Patch_0", "PRM_EQ_SW")),
                ty: Some(p("Patch_0", "PRM_EQ_TYPE")),
                variant: None,
                colour: None,
                sections: vec![
                    sec("EQ", "Patch_0", 48..999, Filter::EqType),
                    sec("EQ 2", "Eq(2)", 0..999, Filter::EqType),
                ],
                knob_names: &["LOW GAIN", "HIGH GAIN", "LEVEL"],
            },
            NodeDef {
                node: Amp,
                title: "AMP",
                hue: rgb(0x1a1714),
                sw: None,
                ty: None,
                variant: None,
                colour: None,
                sections: vec![
                    sec("AMP", "Patch_0", 16..48, Filter::None),
                    sec("CABINET", "Patch_2", 35..36, Filter::None),
                    // solo EQ + solo delay (MkII V2): engage with the SOLO switch on the Amp tab
                    sec("SOLO FX", "Patch_Mk2V2", 0..999, Filter::None),
                    sec("CONTOUR", "Contour(1)", 0..999, Filter::None),
                    sec("GLOBAL", "Patch_1", 38..999, Filter::None),
                ],
                knob_names: &[],
            },
            NodeDef {
                // FX LOOP: the Katana's SEND/RETURN jacks
                node: SendReturn,
                title: "FX LOOP",
                hue: rgb(0x46505c),
                sw: Some(p("Patch_1", "PRM_SEND_RETURN_SW")),
                ty: Some(p("Patch_1", "PRM_SEND_RETURN_MODE")),
                variant: None,
                colour: None,
                sections: vec![sec("SEND/RETURN", "Patch_1", 30..34, Filter::None)],
                knob_names: &["SEND LEVEL", "RETURN LEVEL"],
            },
            NodeDef {
                node: Fx,
                title: "FX",
                hue: rgb(0x615272),
                sw: Some(p("Fx(2)", "PRM_FX1_SW")),
                ty: Some(p("Fx(2)", "PRM_FX1_FXTYPE")),
                variant: Some(Variant {
                    asgn: 10,
                    sel: 27,
                    led: 15,
                }),
                colour: None,
                sections: vec![sec("FX", "Fx(2)", 0..999, Filter::FxType)],
                knob_names: &[],
            },
            NodeDef {
                node: Delay,
                title: "DELAY",
                hue: rgb(0xe2af55),
                sw: Some(p("Delay(1)", "PRM_DLY_SW")),
                ty: Some(p("Delay(1)", "PRM_DLY_TYPE")),
                variant: Some(Variant {
                    asgn: 13,
                    sel: 28,
                    led: 16,
                }),
                colour: None,
                sections: vec![sec("DELAY", "Delay(1)", 0..999, Filter::None)],
                knob_names: &["DELAY TIME", "FEEDBACK", "EFFECT LEVEL"],
            },
            NodeDef {
                node: Delay2,
                title: "DELAY 2",
                hue: rgb(0x866036),
                sw: Some(p("Delay(2)", "PRM_DLY_SW")),
                ty: Some(p("Delay(2)", "PRM_DLY_TYPE")),
                variant: Some(Variant {
                    asgn: 19,
                    sel: 28,
                    led: 16,
                }),
                colour: None,
                sections: vec![sec("DELAY 2", "Delay(2)", 0..999, Filter::None)],
                knob_names: &["DELAY TIME", "FEEDBACK", "EFFECT LEVEL"],
            },
            NodeDef {
                node: Reverb,
                title: "REVERB",
                hue: rgb(0x386653),
                sw: Some(p("Patch_1", "PRM_REVERB_SW")),
                ty: Some(p("Patch_1", "PRM_REVERB_TYPE")),
                variant: Some(Variant {
                    asgn: 16,
                    sel: 29,
                    led: 17,
                }),
                colour: None,
                sections: vec![sec("REVERB", "Patch_1", 0..12, Filter::None)],
                knob_names: &["REVERB TIME", "EFFECT LEVEL", "PRE DELAY"],
            },
        ];
        Panel {
            model: Model::Mk2,
            knobs,
            amp_type: p("Patch_0", "PRM_PREAMP_A_TYPE"),
            nodes,
            routing_block: Some(bi("Patch_2")),
        }
    }

    /// Up to three params for the pedal face.
    pub fn pedal_knobs(&self, d: &NodeDef, patch: &Patch) -> Vec<ParamRef> {
        if d.node == Node::Amp {
            // amp head: gain, middle, volume
            return [0, 2, 5].iter().map(|&i| self.knobs[i].r).collect();
        }
        let all = self.section_params(&self.sections(d, patch)[0], patch);
        let numeric: Vec<ParamRef> = all
            .into_iter()
            .filter(|r| {
                r.param.labels.is_empty() && r.param.max - r.param.min >= 10 && r.param.name != "SW"
            })
            .collect();
        let mut out: Vec<ParamRef> = vec![];
        for name in d.knob_names {
            if let Some(r) = numeric.iter().find(|r| {
                r.param.name == *name && !out.iter().any(|o| std::ptr::eq(o.param, r.param))
            }) {
                out.push(*r);
            }
        }
        for r in &numeric {
            if out.len() >= 3 {
                break;
            }
            if !out.iter().any(|o| std::ptr::eq(o.param, r.param)) && r.param.name != "DIRECT MIX" {
                out.push(*r);
            }
        }
        out.truncate(3);
        out
    }

    pub fn node(&self, n: Node) -> &NodeDef {
        self.nodes.iter().find(|d| d.node == n).expect("node def")
    }

    /// Selected colour (0..=2) of a Gen 3 node; None for nodes without colours and for MkII
    /// nodes (their colour lives in Patch_2, see `App::variant_sel`).
    pub fn colour(&self, d: &NodeDef, patch: &Patch) -> Option<usize> {
        d.colour
            .as_ref()
            .map(|c| patch.get(c.sel).clamp(0, 2) as usize)
    }

    /// A block of the node's first colour → the same block of the selected colour.
    fn rebase(&self, d: &NodeDef, patch: &Patch, block: usize) -> usize {
        match (&d.colour, self.colour(d, patch)) {
            (Some(c), Some(i)) => c
                .groups
                .iter()
                .find(|g| g[0] == block)
                .map_or(block, |g| g[i]),
            _ => block,
        }
    }

    fn rebase_ref(&self, d: &NodeDef, patch: &Patch, r: ParamRef) -> ParamRef {
        ParamRef {
            block: self.rebase(d, patch, r.block),
            ..r
        }
    }

    /// The node's TYPE param in the block that sounds now.
    pub fn ty(&self, d: &NodeDef, patch: &Patch) -> Option<ParamRef> {
        d.ty.map(|r| self.rebase_ref(d, patch, r))
    }

    /// The node's inspector sections, on the blocks of the selected colour.
    pub fn sections(&self, d: &NodeDef, patch: &Patch) -> Vec<Section> {
        d.sections
            .iter()
            .map(|s| Section {
                block: self.rebase(d, patch, s.block),
                ty: s.ty.map(|r| self.rebase_ref(d, patch, r)),
                ..s.clone()
            })
            .collect()
    }

    /// Editable, named params of a section for the given patch.
    pub fn section_params(&self, s: &Section, patch: &Patch) -> Vec<ParamRef> {
        let blocks = patch.defs();
        let ty = |prm: &str| {
            if let Some(r) = s.ty {
                return patch.get(r);
            }
            blocks[s.block]
                .params
                .iter()
                .find(|d| d.prm == prm)
                .map(|d| {
                    patch.get(ParamRef {
                        model: patch.model(),
                        block: s.block,
                        param: d,
                    })
                })
                .unwrap_or(0)
        };
        let fx_type = ty("PRM_FX1_FXTYPE");
        let pedal = ty("PRM_PEDAL_FX_TYPE");
        let eq = ty("PRM_EQ_TYPE");
        let gen3_geq = s.ty.is_some() && blocks[s.block].key.starts_with("EQ_GE10");
        blocks[s.block]
            .params
            .iter()
            .filter(|d| s.idx.contains(&d.idx) && !d.name.is_empty() && d.min < d.max)
            .filter(|d| match s.filter {
                Filter::None => true,
                Filter::FxType => fx_group_types(d.prm).map_or(true, |t| t.contains(&fx_type)),
                // GE-10 owns PRM_EQ_GEQ_*, the parametric EQ every other PRM_EQ_* band; the
                // Gen 3 keeps each in a block of its own
                Filter::EqType if s.ty.is_some() => gen3_geq == (eq == 1),
                Filter::EqType => d.prm.contains("_GEQ_") == (eq == 1),
                Filter::PedalType => {
                    let g = if d.prm.contains("_WAH_") || d.prm.contains("_PEDALWAH_") {
                        Some(0)
                    } else if d.prm.contains("_PEDAL_BEND_") || d.prm.contains("_PEDALFX_BEND_") {
                        Some(1)
                    } else if d.prm.contains("_EVH95_") || d.prm.contains("_EWAH_") {
                        Some(2)
                    } else {
                        None
                    };
                    g.map_or(true, |g| g == pedal)
                }
            })
            .filter(|d| !d.prm.ends_with("_SW") || !matches!(s.filter, Filter::FxType))
            .map(|d: &'static ParamDef| ParamRef {
                model: patch.model(),
                block: s.block,
                param: d,
            })
            .collect()
    }
}

/// Human group name from a BTS param id: PRM_PREAMP_A_GAIN → "AMP".
pub fn group_of(d: &ParamDef) -> String {
    let s = d.prm.strip_prefix("PRM_").unwrap_or(d.prm);
    let s = s.strip_prefix("FX1_").unwrap_or(s);
    let g = s.split('_').next().unwrap_or("");
    match g {
        "2" | "2x2CHORUS" => "2x2 CHORUS".into(),
        "EVH" => "MXR / EVH".into(),
        "ODDS" => "BOOSTER".into(),
        "DLY" => "DELAY".into(),
        "PREAMP" => "PREAMP".into(),
        "NS1" => "NOISE SUPPRESSOR".into(),
        other => other
            .replace("ADCOMP", "COMP")
            .replace("ACPROCESS", "AC.PROCESSOR"),
    }
}

/// Short label under a pedal knob (fits ~30px at 10.5px Barlow Semi Condensed).
pub fn short(name: &str) -> String {
    match name {
        "EFFECT LEVEL" | "LEVEL" => "Level".into(),
        "DELAY TIME" | "REVERB TIME" => "Time".into(),
        "PEDAL POS" => "Pedal".into(),
        "SEND LEVEL" => "Send".into(),
        "RETURN LEVEL" => "Return".into(),
        "THRESHOLD" => "Thresh".into(),
        "SUSTAIN" => "Sust".into(),
        "GAIN" => "Gain".into(),
        "MIDDLE" => "Mid".into(),
        "ATTACK" => "Attack".into(),
        "FEEDBACK" => "Fdbk".into(),
        "FREQUENCY" => "Freq".into(),
        "RESONANCE" => "Reso".into(),
        "SENSITIVITY" => "Sens".into(),
        "RELEASE" => "Release".into(),
        "PRE DELAY" => "Pre".into(),
        "LOW GAIN" => "Low".into(),
        "HIGH GAIN" => "High".into(),
        "LOW-MID GAIN" => "Lo-Mid".into(),
        "HIGH-MID GAIN" => "Hi-Mid".into(),
        "VOLUME" => "Vol".into(),
        other => {
            // multi-word names: the last word carries the meaning ("PEDAL MIN" → "Min")
            let w = other
                .split([' ', '_'])
                .filter(|w| !w.is_empty())
                .last()
                .unwrap_or(other);
            if w != other {
                return short(w); // "CHORUS FREQUENCY" → "Freq", not "Frequen"
            }
            let mut c = w.chars();
            match c.next() {
                Some(f) => f
                    .to_uppercase()
                    .chain(c.flat_map(|x| x.to_lowercase()))
                    .take(7)
                    .collect(),
                None => String::new(),
            }
        }
    }
}

pub const STATUS: usize = blk::STATUS;

#[cfg(test)]
mod tests {
    use super::*;
    use katana_core::Patch;

    #[test]
    fn knob_labels_use_the_meaningful_word() {
        assert_eq!(short("FREQUENCY"), "Freq");
        assert_eq!(short("CHORUS FREQUENCY"), "Freq");
        assert_eq!(short("PEDAL MIN"), "Min");
        assert_eq!(short("DELAY TIME"), "Time");
    }

    fn names(p: &Panel, patch: &Patch) -> Vec<&'static str> {
        let d = p.node(Node::Eq);
        p.section_params(&p.sections(d, patch)[0], patch)
            .iter()
            .map(|r| r.param.name)
            .collect()
    }

    fn prms(p: &Panel, n: Node, patch: &Patch, sec: usize) -> Vec<&'static str> {
        let d = p.node(n);
        p.section_params(&p.sections(d, patch)[sec], patch)
            .iter()
            .map(|r| r.param.prm)
            .collect()
    }

    #[test]
    fn gen3_colour_moves_the_node_to_its_block() {
        let p = Panel::gen3();
        let mut patch = Patch::new(Model::Gen3);
        let d = p.node(Node::Mod);
        let key = |patch: &Patch| Model::Gen3.blocks()[p.sections(d, patch)[0].block].key;
        let sel = d.colour.as_ref().unwrap().sel;
        assert_eq!(key(&patch), "FX_DETAIL(1)");
        patch.set(sel, 2);
        assert_eq!(p.colour(d, &patch), Some(2));
        assert_eq!(key(&patch), "FX_DETAIL(3)");
        // the type follows the colour too
        assert_eq!(
            Model::Gen3.blocks()[p.ty(d, &patch).unwrap().block].key,
            "FX(3)"
        );
        // FX sits on the upper half of the FX blocks
        let f = p.node(Node::Fx);
        patch.set(f.colour.as_ref().unwrap().sel, 1);
        assert_eq!(
            Model::Gen3.blocks()[p.sections(f, &patch)[0].block].key,
            "FX_DETAIL(5)"
        );
    }

    #[test]
    fn gen3_fx_shows_only_its_type() {
        let p = Panel::gen3();
        let mut patch = Patch::new(Model::Gen3);
        let ty = p.ty(p.node(Node::Mod), &patch).unwrap();
        patch.set(ty, 14); // PHASER
        let ph = prms(&p, Node::Mod, &patch, 0);
        assert!(
            !ph.is_empty() && ph.iter().all(|n| n.contains("_PHASER_")),
            "{ph:?}"
        );
        patch.set(ty, 0); // T.WAH
        let tw = prms(&p, Node::Mod, &patch, 0);
        assert!(
            !tw.is_empty() && tw.iter().all(|n| n.contains("_TWAH_")),
            "{tw:?}"
        );
    }

    #[test]
    fn gen3_eq_shows_the_block_of_its_type() {
        let p = Panel::gen3();
        let mut patch = Patch::new(Model::Gen3);
        let ty = p.node(Node::Eq).ty.unwrap();
        patch.set(ty, 0);
        assert!(!prms(&p, Node::Eq, &patch, 0).is_empty());
        assert!(prms(&p, Node::Eq, &patch, 1).is_empty());
        patch.set(ty, 1);
        assert!(prms(&p, Node::Eq, &patch, 0).is_empty());
        assert!(!prms(&p, Node::Eq, &patch, 1).is_empty());
    }

    #[test]
    fn gen3_pedal_fx_follows_its_type() {
        let p = Panel::gen3();
        let mut patch = Patch::new(Model::Gen3);
        let ty = p.node(Node::PedalFx).ty.unwrap();
        let mut seen = Vec::new();
        for v in ty.param.min..=ty.param.max {
            patch.set(ty, v);
            let got = prms(&p, Node::PedalFx, &patch, 0);
            assert!(!got.is_empty(), "type {v}");
            seen.push(got);
        }
        seen.dedup();
        assert_eq!(
            seen.len() as i16,
            ty.param.max - ty.param.min + 1,
            "each pedal type has its own params"
        );
    }

    #[test]
    fn eq_shows_only_bands_of_its_type() {
        let p = Panel::new();
        let mut patch = Patch::default();
        let ty = p.node(Node::Eq).ty.unwrap();

        patch.set(ty, 0);
        let peq = names(&p, &patch);
        assert!(peq.contains(&"LOW-MID FREQ") && peq.contains(&"HIGH CUT"));
        assert!(!peq.contains(&"31Hz"), "{peq:?}");

        patch.set(ty, 1);
        let geq = names(&p, &patch);
        assert!(geq.contains(&"31Hz") && geq.contains(&"16KHz"));
        assert!(!geq.contains(&"LOW-MID FREQ"), "{geq:?}");
        assert_eq!(geq.iter().filter(|n| **n == "LEVEL").count(), 1);
    }
}

/// Gen 3 id of a MkII parameter the editor looks up by name (EQ curve, delay sync).
pub fn gen3_prm(mk2: &str) -> Option<&'static str> {
    katana_core::convert::gen3_equivalent(mk2)
}
