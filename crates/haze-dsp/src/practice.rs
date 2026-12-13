//! Practice suite: stereo phrase looper and a sampled groove drum machine / metronome.
//! Both run inside the audio callback without allocating: the looper's memory arrives once
//! through `Cmd::SetLoopBuffer`, drum recordings are embedded PCM.

use crate::filters::flush;
use std::f32::consts::TAU;

// ------------------------------------------------------------------ looper

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LoopState {
    Empty = 0,
    Recording = 1,
    Playing = 2,
    Overdubbing = 3,
    Stopped = 4,
}

impl LoopState {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => LoopState::Recording,
            2 => LoopState::Playing,
            3 => LoopState::Overdubbing,
            4 => LoopState::Stopped,
            _ => LoopState::Empty,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopAction {
    /// REC → PLAY → DUB → PLAY … (one-button looper)
    Cycle,
    Stop,
    Play,
    /// drop the last overdub layer
    Undo,
    Clear,
}

/// Base loop + one overdub layer (single-level undo). Merging a layer into the base and
/// discarding an undone layer both happen incrementally, one sample per played sample,
/// so no operation ever touches the whole buffer at once.
pub struct Looper {
    /// interleaved stereo: [base L, base R, layer L, layer R] per frame
    buf: Box<[f32]>,
    pub state: LoopState,
    pub len: usize,
    pub pos: usize,
    layer_live: bool,
    merge_left: usize,
    wipe_left: usize,
    /// running export: destination (interleaved L, R) and frames copied so far
    export: Option<(Box<[f32]>, usize)>,
}

impl Looper {
    pub fn new() -> Self {
        Looper {
            buf: Box::new([]),
            state: LoopState::Empty,
            len: 0,
            pos: 0,
            layer_live: false,
            merge_left: 0,
            wipe_left: 0,
            export: None,
        }
    }

    /// Start copying the mixed loop into `dst` (needs `2 * len` samples). `pump_export` does
    /// the work a slice per audio block, so a 60 s loop never costs one long callback.
    /// Err: nothing to export or `dst` too small; the box comes back untouched.
    pub fn begin_export(&mut self, dst: Box<[f32]>) -> Result<(), Box<[f32]>> {
        if self.len == 0 || dst.len() < self.len * 2 || self.export.is_some() {
            return Err(dst);
        }
        self.export = Some((dst, 0));
        Ok(())
    }

    /// Copy up to `frames` frames of a running export; returns the finished destination and
    /// the number of frames in it.
    /// `extra`: the other tracks, summed into the copy (they share this loop's length).
    pub fn pump_export(&mut self, frames: usize, extra: &[Looper]) -> Option<(Box<[f32]>, usize)> {
        let (mut dst, mut done) = self.export.take()?;
        let end = (done + frames).min(self.len);
        for f in done..end {
            let (mut l, mut r) = self.mixed(f);
            for t in extra.iter().filter(|t| t.len == self.len) {
                let (a, b) = t.mixed(f);
                l += a;
                r += b;
            }
            dst[f * 2] = l;
            dst[f * 2 + 1] = r;
        }
        done = end;
        if end >= self.len {
            return Some((dst, self.len));
        }
        self.export = Some((dst, done));
        None
    }

    /// What this track plays at frame `f`: base plus the live overdub layer.
    #[inline]
    pub fn mixed(&self, f: usize) -> (f32, f32) {
        let i = f * 4;
        if self.layer_live {
            (
                self.buf[i] + self.buf[i + 2],
                self.buf[i + 1] + self.buf[i + 3],
            )
        } else {
            (self.buf[i], self.buf[i + 1])
        }
    }

    /// Become a silent track of a loop another track recorded: same length, same position, ready
    /// to take an overdub. False when this track's memory is too small for that length.
    pub fn follow(&mut self, len: usize, pos: usize) -> bool {
        if len == 0 || self.capacity() < len {
            return false;
        }
        self.len = len;
        self.pos = pos % len;
        self.layer_live = false;
        self.merge_left = 0;
        self.wipe_left = 0;
        self.state = LoopState::Playing;
        true
    }

    /// Abandon a running export; the destination goes back so it can be reported as cancelled.
    pub fn cancel_export(&mut self) -> Option<Box<[f32]>> {
        self.export.take().map(|(dst, _)| dst)
    }

    /// Install a ready-made loop (`frames` stereo frames in the buffer's [base L, base R, 0, 0]
    /// layout) and start playing it. Returns the old buffer for freeing elsewhere.
    pub fn load(&mut self, b: Box<[f32]>, frames: usize) -> Box<[f32]> {
        let old = self.set_buffer(b);
        self.export = None;
        self.len = frames.min(self.capacity());
        self.pos = 0;
        self.merge_left = 0;
        self.wipe_left = 0;
        if self.len >= 2400 {
            self.state = LoopState::Playing;
        } else {
            self.len = 0;
        }
        old
    }

    pub fn capacity(&self) -> usize {
        self.buf.len() / 4
    }

    /// Install memory (UI thread allocates it); returns the old buffer for freeing elsewhere.
    pub fn set_buffer(&mut self, b: Box<[f32]>) -> Box<[f32]> {
        self.state = LoopState::Empty;
        self.len = 0;
        self.pos = 0;
        self.layer_live = false;
        std::mem::replace(&mut self.buf, b)
    }

    pub fn action(&mut self, a: LoopAction) {
        if self.capacity() == 0 {
            return;
        }
        use LoopState::*;
        match (a, self.state) {
            (LoopAction::Cycle, Empty) => {
                self.len = 0;
                self.pos = 0;
                self.state = Recording;
            }
            (LoopAction::Cycle, Recording) => self.close_loop(),
            (LoopAction::Cycle, Playing) | (LoopAction::Cycle, Stopped) => self.start_dub(),
            (LoopAction::Cycle, Overdubbing) => self.state = Playing,
            (LoopAction::Play, Stopped) => self.state = Playing,
            (LoopAction::Play, Recording) => self.close_loop(),
            (LoopAction::Stop, Recording) => {
                self.close_loop();
                self.state = Stopped;
            }
            (LoopAction::Stop, Playing | Overdubbing) => {
                self.state = Stopped;
                self.pos = 0;
            }
            // a second STOP rewinds a stopped loop, so every track resumes from the same place
            (LoopAction::Stop, Stopped) => self.pos = 0,
            (LoopAction::Undo, Playing | Overdubbing | Stopped) => {
                if self.layer_live {
                    self.layer_live = false;
                    self.merge_left = 0;
                    self.wipe_left = self.len;
                    if self.state == Overdubbing {
                        self.state = Playing;
                    }
                }
            }
            (LoopAction::Clear, _) => {
                self.state = Empty;
                self.len = 0;
                self.pos = 0;
                self.layer_live = false;
                self.merge_left = 0;
                self.wipe_left = 0;
            }
            _ => {}
        }
    }

    fn close_loop(&mut self) {
        if self.len < 2400 {
            // shorter than ~50 ms: treat as a mis-press
            self.state = LoopState::Empty;
            self.len = 0;
            return;
        }
        self.pos = 0;
        self.state = LoopState::Playing;
        // layer slots were zeroed while recording
        self.layer_live = false;
    }

    fn start_dub(&mut self) {
        if self.layer_live {
            // previous layer becomes part of the base as the loop plays on
            self.merge_left = self.len;
        }
        self.layer_live = true;
        self.state = LoopState::Overdubbing;
    }

    /// Process one frame: records/overdubs `(l, r)`, returns the loop playback to mix in.
    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        let cap = self.capacity();
        match self.state {
            LoopState::Empty | LoopState::Stopped => {
                // keep incremental housekeeping going while stopped
                if self.state == LoopState::Stopped && self.len > 0 {
                    self.housekeep(self.pos);
                    self.pos = (self.pos + 1) % self.len;
                }
                (0.0, 0.0)
            }
            LoopState::Recording => {
                if self.len >= cap {
                    self.close_loop();
                    return (0.0, 0.0);
                }
                let i = self.len * 4;
                self.buf[i] = l;
                self.buf[i + 1] = r;
                self.buf[i + 2] = 0.0;
                self.buf[i + 3] = 0.0;
                self.len += 1;
                (0.0, 0.0)
            }
            LoopState::Playing | LoopState::Overdubbing => {
                let p = self.pos;
                self.housekeep(p);
                let i = p * 4;
                if self.state == LoopState::Overdubbing {
                    // overdub decays the existing layer a little, like a tape looper
                    self.buf[i + 2] = flush(self.buf[i + 2] * 0.98 + l);
                    self.buf[i + 3] = flush(self.buf[i + 3] * 0.98 + r);
                }
                let (ol, or) = if self.layer_live {
                    (
                        self.buf[i] + self.buf[i + 2],
                        self.buf[i + 1] + self.buf[i + 3],
                    )
                } else {
                    (self.buf[i], self.buf[i + 1])
                };
                self.pos = (p + 1) % self.len.max(1);
                (ol, or)
            }
        }
    }

    #[inline]
    fn housekeep(&mut self, p: usize) {
        let i = p * 4;
        if self.merge_left > 0 {
            self.buf[i] += self.buf[i + 2];
            self.buf[i + 1] += self.buf[i + 3];
            self.buf[i + 2] = 0.0;
            self.buf[i + 3] = 0.0;
            self.merge_left -= 1;
        } else if self.wipe_left > 0 {
            self.buf[i + 2] = 0.0;
            self.buf[i + 3] = 0.0;
            self.wipe_left -= 1;
        }
    }
}

/// A .wav as a looper buffer of `capacity` frames at `fs`: any bit depth, mono or stereo,
/// linearly resampled and cut to the capacity. Returns the buffer and the frames used.
pub fn loop_from_wav(
    path: &std::path::Path,
    fs: f32,
    capacity: usize,
) -> Result<(Box<[f32]>, usize), String> {
    let mut r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap_or(0.0)).collect(),
        hound::SampleFormat::Int => {
            let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>()
                .map(|s| s.unwrap_or(0) as f32 * k)
                .collect()
        }
    };
    let n = raw.len() / ch;
    if n == 0 {
        return Err("empty WAV file".into());
    }
    let at = |f: usize, c: usize| raw[f.min(n - 1) * ch + c.min(ch - 1)];
    let ratio = spec.sample_rate as f32 / fs;
    let frames = (((n as f32) / ratio) as usize).min(capacity);
    if frames < 2400 {
        return Err("the file is shorter than 50 ms".into());
    }
    let mut buf = vec![0f32; capacity * 4].into_boxed_slice();
    for f in 0..frames {
        let p = f as f32 * ratio;
        let j = p as usize;
        let t = p - j as f32;
        for c in 0..2 {
            let a = at(j, c);
            let b = at(j + 1, c);
            buf[f * 4 + c] = a + (b - a) * t;
        }
    }
    Ok((buf, frames))
}

impl Default for Looper {
    fn default() -> Self {
        Self::new()
    }
}

// ------------------------------------------------------------------ drum machine

/// Groove names in UI order; 0 is the metronome (its bar follows the time signature).
pub const PATTERNS: [&str; 15] = [
    "Metronome",
    "Rock",
    "Pop",
    "Funk",
    "Shuffle",
    "Half-time",
    "Metal",
    "6/8",
    "Disco",
    "Punk",
    "Blues 12/8",
    "Reggae",
    "Hip-hop",
    "Bossa",
    "Train",
];
/// `P::DrumPattern` value of the user groove, the one written into `P::DrumUser0..`.
pub const USER: usize = PATTERNS.len();
/// Metronome time signatures.
pub const SIGNATURES: [&str; 3] = ["4/4", "3/4", "6/8"];
/// Rows of the user groove's step grid, in `P::DrumUser0..` order (= the first eight voices).
pub const USER_ROWS: [&str; 8] = [
    "Kick", "Snare", "Hi-hat", "Open hat", "Ride", "Crash", "Tom hi", "Tom lo",
];
/// Steps in a user row: a bar of 16ths (the first 12 of them in 3/4).
pub const USER_STEPS: usize = 16;
/// Mix groups of the kit (`P::DrumKickLv..`, in this order).
pub const KIT_GROUPS: [&str; 6] = ["Kick", "Snare", "Hats", "Cymbals", "Toms", "Click"];

const VOICES: usize = 10;
const KICK: usize = 0;
const SNARE: usize = 1;
const HAT: usize = 2;
const OPEN: usize = 3;
const RIDE: usize = 4;
const CRASH: usize = 5;
const TOM_HI: usize = 6;
const TOM_LO: usize = 7;
const CLICK_HI: usize = 8;
const CLICK: usize = 9;
/// mix group (`KIT_GROUPS`) of every voice
const GROUP: [usize; VOICES] = [0, 1, 2, 2, 3, 3, 4, 4, 5, 5];

/// One groove written as drum-tab lines on a 16th grid (12 steps for 6/8 and 3/4, or a
/// triplet grid for 12/8). `X` accent, `x` normal, `g` ghost note, `.` rest.
struct Groove {
    kick: &'static str,
    snare: &'static str,
    hat: &'static str,
    open: &'static str,
    ride: &'static str,
    /// fraction of a beat taken by the on-beat 8th (0.5 straight, 0.667 shuffle)
    swing: f32,
    /// steps per quarter-note beat: 4 (16ths) or 3 (8th-note triplets, 12/8)
    div: usize,
}

const GROOVES: [Groove; 15] = [
    // metronome placeholder: built from the time signature
    Groove {
        kick: "",
        snare: "",
        hat: "",
        open: "",
        ride: "",
        swing: 0.5,
        div: 4,
    },
    // Rock
    Groove {
        kick: "X.....x.X.x.....",
        snare: "....X.......X...",
        hat: "X.x.X.x.X.x.X.x.",
        open: "................",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Pop
    Groove {
        kick: "X......xX.......",
        snare: "....X..g....X...",
        hat: "XxxxXxxxXxxxXxx.",
        open: "...............x",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Funk
    Groove {
        kick: "X..x..x...X..x..",
        snare: "....X..g.g..X..g",
        hat: "XxXxXxXxXxXxXx.x",
        open: "..............x.",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Shuffle
    Groove {
        kick: "X.......X.x.....",
        snare: "....X.......X...",
        hat: "X.x.X.x.X.x.X.x.",
        open: "................",
        ride: "................",
        swing: 2.0 / 3.0,
        div: 4,
    },
    // Half-time
    Groove {
        kick: "X.......x.x.....",
        snare: "........X.......",
        hat: "X.x.x.x.X.x.x.x.",
        open: "................",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Metal
    Groove {
        kick: "XxXxXxXxXxXxXxXx",
        snare: "....X.......X...",
        hat: "................",
        open: "................",
        ride: "X.x.X.x.X.x.X.x.",
        swing: 0.5,
        div: 4,
    },
    // 6/8
    Groove {
        kick: "X.....x.....",
        snare: "......X.....",
        hat: "X.x.x.X.x.x.",
        open: "............",
        ride: "............",
        swing: 0.5,
        div: 4,
    },
    // Disco: four on the floor, open hat on the off-beats
    Groove {
        kick: "X...X...X...X...",
        snare: "....X.......X...",
        hat: "x.x.x.x.x.x.x.x.",
        open: "..x...x...x...x.",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Punk: driving 8ths, kick on every "and" of 2 and 4
    Groove {
        kick: "X.x...x.X.x...x.",
        snare: "....X.......X...",
        hat: "X.X.X.X.X.X.X.X.",
        open: "................",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Blues 12/8: triplet grid, ride on the shuffle
    Groove {
        kick: "X.....X..x..",
        snare: "...X.....X..",
        hat: "............",
        open: "............",
        ride: "X.xX.xX.xX.x",
        swing: 0.5,
        div: 3,
    },
    // Reggae one drop: kick and snare together on 3
    Groove {
        kick: "........X.......",
        snare: "........X.......",
        hat: "x.X.x.X.x.X.x.X.",
        open: "................",
        ride: "................",
        swing: 0.56,
        div: 4,
    },
    // Hip-hop: lazy swung 16ths
    Groove {
        kick: "X......x..X.....",
        snare: "....X.......X..g",
        hat: "X.x.X.x.X.x.X.x.",
        open: "................",
        ride: "................",
        swing: 0.6,
        div: 4,
    },
    // Bossa: surdo kick and a clave-like rim on the snare
    Groove {
        kick: "X..xX..xX..xX..x",
        snare: "x..x..x...x..x..",
        hat: "x.x.x.x.x.x.x.x.",
        open: "................",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
    // Train: country two-step, ghosted 16ths on the snare
    Groove {
        kick: "X.......X.......",
        snare: "gxgxXgxggxgxXgxg",
        hat: "................",
        open: "................",
        ride: "................",
        swing: 0.5,
        div: 4,
    },
];

fn vel(c: u8) -> f32 {
    match c {
        b'X' => 1.0,
        b'x' => 0.72,
        b'g' => 0.3,
        _ => 0.0,
    }
}

/// Velocity of a user grid cell: 0 rest, 1 ghost, 2 normal, 3 accent.
pub fn cell_vel(c: u32) -> f32 {
    match c & 3 {
        1 => 0.3,
        2 => 0.72,
        3 => 1.0,
        _ => 0.0,
    }
}

fn vel_cell(v: f32) -> u32 {
    if v >= 0.9 {
        3
    } else if v >= 0.5 {
        2
    } else if v > 0.0 {
        1
    } else {
        0
    }
}

/// Cell `step` of a packed user row (2 bits per step).
pub fn row_cell(row: u32, step: usize) -> u32 {
    if step >= USER_STEPS {
        return 0;
    }
    (row >> (2 * step)) & 3
}

/// The row with cell `step` set to `c` (0..3).
pub fn row_set(row: u32, step: usize, c: u32) -> u32 {
    if step >= USER_STEPS {
        return row;
    }
    let sh = 2 * step;
    (row & !(3 << sh)) | ((c & 3) << sh)
}

/// Steps in a bar and the steps that make one counted beat group, for the UI's step lights
/// and beat lamps: (bar steps, steps per beat lamp, steps per accent group).
pub fn bar_shape(pattern: usize, sig: usize, user_len: usize) -> (usize, usize, usize) {
    match pattern {
        0 => match sig {
            1 => (12, 4, 12),
            2 => (12, 2, 6),
            _ => (16, 4, 16),
        },
        7 => (12, 2, 6),
        p if p >= USER => {
            let n = if user_len <= 12 { 12 } else { 16 };
            (n, 4, n)
        }
        p => {
            let g = &GROOVES[p.min(GROOVES.len() - 1)];
            (g.kick.len(), g.div, g.kick.len())
        }
    }
}

/// A preset groove as user rows (to start editing from): packed rows and the bar length.
/// The metronome comes out as a hi-hat on every beat with the downbeat accented; a 12/8
/// triplet bar does not fit a 16th grid, so its four beats are stretched over 16 steps.
pub fn groove_rows(pattern: usize, sig: usize) -> ([u32; 8], usize) {
    rows_of(pattern, sig, true)
}

/// A preset groove as it plays, step for step (for showing it): packed rows and bar length.
pub fn groove_grid(pattern: usize, sig: usize) -> ([u32; 8], usize) {
    rows_of(pattern, sig, false)
}

fn rows_of(pattern: usize, sig: usize, fit: bool) -> ([u32; 8], usize) {
    let mut rows = [0u32; 8];
    let bar = if pattern == 0 {
        metronome(sig.min(2))
    } else {
        parse(&GROOVES[pattern.min(GROOVES.len() - 1)])
    };
    let stretch = fit && bar.div == 3;
    let len = if stretch { 16 } else { bar.len.min(USER_STEPS) };
    for (i, st) in bar.steps.iter().enumerate().take(bar.len) {
        let at = if stretch { i * 4 / 3 } else { i };
        if at >= USER_STEPS {
            continue;
        }
        for (r, row) in rows.iter_mut().enumerate() {
            *row = row_set(*row, at, vel_cell(st[r]).max(row_cell(*row, at)));
        }
        if st[CLICK_HI] > 0.0 || st[CLICK] > 0.0 {
            let c = if st[CLICK_HI] > 0.0 { 3 } else { 2 };
            rows[HAT] = row_set(rows[HAT], at, c);
        }
    }
    (rows, len)
}

/// A pattern ready to play: per step, the velocity of each voice.
struct Bar {
    steps: Vec<[f32; VOICES]>,
    /// steps in use (the user bar keeps all 16 allocated and plays 12 or 16)
    len: usize,
    div: usize,
    swing: f32,
    fills: bool,
}

fn metronome(sig: usize) -> Bar {
    // 4/4: four quarters; 3/4: three; 6/8: six 8ths, accents on 1 and 4
    let (n, hits): (usize, &[(usize, usize)]) = match sig {
        1 => (12, &[(0, CLICK_HI), (4, CLICK), (8, CLICK)]),
        2 => (
            12,
            &[
                (0, CLICK_HI),
                (2, CLICK),
                (4, CLICK),
                (6, CLICK_HI),
                (8, CLICK),
                (10, CLICK),
            ],
        ),
        _ => (16, &[(0, CLICK_HI), (4, CLICK), (8, CLICK), (12, CLICK)]),
    };
    let mut steps = vec![[0.0; VOICES]; n];
    for &(i, v) in hits {
        steps[i][v] = if sig == 2 && i == 6 { 0.75 } else { 1.0 };
    }
    Bar {
        steps,
        len: n,
        div: 4,
        swing: 0.5,
        fills: false,
    }
}

fn parse(g: &Groove) -> Bar {
    let n = g.kick.len();
    let mut steps = vec![[0.0; VOICES]; n];
    for (voice, line) in [
        (KICK, g.kick),
        (SNARE, g.snare),
        (HAT, g.hat),
        (OPEN, g.open),
        (RIDE, g.ride),
    ] {
        for (i, c) in line.bytes().enumerate().take(n) {
            steps[i][voice] = vel(c);
        }
    }
    Bar {
        steps,
        len: n,
        div: g.div,
        swing: g.swing,
        fills: n > 0,
    }
}

/// Feel and mix of the kit, set once per audio block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kit {
    /// kick, snare and toms, in semitones (−6..+6)
    pub tune: f32,
    /// ring length multiplier of drums and cymbals (0.4 tight … 2 roomy)
    pub decay: f32,
    /// 0..1: velocity spread and late-hit timing drift
    pub human: f32,
    /// fill every 8 / 4 / 2 bars for 1 / 2 / 3, none for 0
    pub fills: u32,
    /// 0..1: extra swing on the off-beat 16ths (straight → triplet feel), on top of the groove's
    pub swing: f32,
    /// linear gain per `KIT_GROUPS` entry
    pub levels: [f32; 6],
}

impl Default for Kit {
    fn default() -> Self {
        Kit {
            tune: 0.0,
            decay: 1.0,
            human: 0.3,
            fills: 2,
            swing: 0.0,
            levels: [1.0; 6],
        }
    }
}

// Haze Acoustic, mono signed 16-bit little-endian at 44.1 kHz.
macro_rules! layers {
    ($name:literal) => {
        [
            include_bytes!(concat!("../kit/", $name, "-01.pcm")).as_slice(),
            include_bytes!(concat!("../kit/", $name, "-02.pcm")).as_slice(),
            include_bytes!(concat!("../kit/", $name, "-03.pcm")).as_slice(),
            include_bytes!(concat!("../kit/", $name, "-04.pcm")).as_slice(),
            include_bytes!(concat!("../kit/", $name, "-05.pcm")).as_slice(),
        ]
    };
}
#[used]
static KIT_LICENSE: &str = include_str!("../kit/LICENSE.txt");

static KIT: [[&[u8]; 5]; 8] = [
    layers!("36-Kick"),
    layers!("38-Snare"),
    layers!("42-HatClosed"),
    layers!("48-HatSwish"),
    layers!("51-RideTip"),
    layers!("49-Crash1"),
    layers!("45-Tom"),
    layers!("41-FloorTom"),
];

#[derive(Clone, Copy, Default)]
struct Voice {
    amp: f32,
    pos: f64,
    data: &'static [u8],
    decay: f32,
}

/// Velocity per hit with a little random variation, stereo placement like a drum riser,
/// sample-accurate 16th grid with optional swing, a fill every few bars. `Kit` tunes, damps,
/// humanises and mixes it; the user groove is a 16-step grid written through `set_user`.
pub struct Drums {
    fs: f32,
    pub step: usize,
    /// bars started since reset
    pub bar: u32,
    bar_started: bool,
    /// the next tick opens a bar (step 0, on the grid)
    downbeat: bool,
    /// samples into the current step (fraction carried over, so bars average exact length)
    phase: f64,
    /// the current step's hits are still to be played
    fire: bool,
    /// humanised timing: the step's hits land this many samples after its grid point
    fire_at: f64,
    bars: Vec<Bar>,
    meters: [Bar; 3],
    user: Bar,
    user_rows: [u32; 8],
    kit: Kit,
    tune: f32,
    v: [Voice; VOICES],
    // per-voice decay multipliers (per sample)
    k_amp: [f32; VOICES],
    tails: [[Voice; 8]; 8],
    choke: f32,
    seed: u32,
}

impl Drums {
    pub fn new(fs: f32) -> Self {
        let mut d = Drums {
            fs,
            step: 0,
            bar: 0,
            bar_started: false,
            downbeat: true,
            phase: 0.0,
            fire: true,
            fire_at: 0.0,
            bars: GROOVES.iter().map(parse).collect(),
            meters: [metronome(0), metronome(1), metronome(2)],
            user: Bar {
                steps: vec![[0.0; VOICES]; USER_STEPS],
                len: USER_STEPS,
                div: 4,
                swing: 0.5,
                fills: true,
            },
            user_rows: [0; 8],
            kit: Kit::default(),
            tune: 1.0,
            v: [Voice::default(); VOICES],
            k_amp: [0.0; VOICES],
            tails: [[Voice::default(); 8]; 8],
            choke: (-1.0 / (0.006 * fs)).exp(),
            seed: 0x2545_F491,
        };
        d.decays();
        d
    }

    /// Envelope constants for the kit's decay setting (a handful of `exp`, on change only).
    fn decays(&mut self) {
        let fs = self.fs;
        let k = self.kit.decay.clamp(0.25, 3.0);
        let tau = |s: f32| (-1.0 / (s * fs)).exp();
        // Higher decay settings expose more of the recorded room tail.
        for (i, seconds) in [0.30, 0.22, 0.08, 0.32, 0.9, 1.25, 0.32, 0.4]
            .into_iter()
            .enumerate()
        {
            self.k_amp[i] = tau(seconds * 3.0 * k * k);
        }
        self.k_amp[CLICK_HI] = tau(0.012);
        self.k_amp[CLICK] = tau(0.012);
    }

    /// Feel and mix (cheap when unchanged: called every audio block).
    pub fn set_kit(&mut self, k: &Kit) {
        if *k == self.kit {
            return;
        }
        let decay_moved = k.decay != self.kit.decay;
        self.kit = *k;
        self.tune = 2f32.powf(k.tune.clamp(-12.0, 12.0) / 12.0);
        if decay_moved {
            self.decays();
        }
    }

    /// The user groove: packed rows (`row_cell`) and 12 or 16 steps. Rebuilt in place, only
    /// when something changed, so it is safe to call every audio block.
    pub fn set_user(&mut self, rows: [u32; 8], len: usize) {
        let len = if len <= 12 { 12 } else { USER_STEPS };
        if rows == self.user_rows && len == self.user.len {
            return;
        }
        self.user_rows = rows;
        self.user.len = len;
        for (s, st) in self.user.steps.iter_mut().enumerate() {
            *st = [0.0; VOICES];
            for (r, row) in rows.iter().enumerate() {
                st[r] = cell_vel(row_cell(*row, s));
            }
        }
    }

    pub fn reset(&mut self) {
        self.step = 0;
        self.bar = 0;
        self.phase = 0.0;
        self.fire = true;
        self.fire_at = 0.0;
        self.downbeat = true;
    }

    /// True for the one sample at which a new bar began (step 0 triggered).
    pub fn bar_started(&self) -> bool {
        self.bar_started
    }

    /// Steps in a bar of this pattern / time signature.
    pub fn bar_len(&self, pattern: usize, sig: usize) -> usize {
        self.pick(pattern, sig).len
    }

    fn pick(&self, pattern: usize, sig: usize) -> &Bar {
        if pattern == 0 {
            &self.meters[sig.min(2)]
        } else if pattern >= USER {
            &self.user
        } else {
            &self.bars[pattern.min(self.bars.len() - 1)]
        }
    }

    #[inline]
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn hit(&mut self, voice: usize, vel: f32) {
        if vel <= 0.0 {
            return;
        }
        // a little spread so repeated hits are not machine-identical (±8 % at the default feel)
        let spread = 0.02 + 0.2 * self.kit.human.clamp(0.0, 1.0);
        let v = (vel * (1.0 + spread * self.noise())).clamp(0.0, 1.0);
        if voice >= CLICK_HI {
            self.v[voice].amp = v;
            return;
        }
        if voice == HAT {
            for tail in &mut self.tails[OPEN] {
                tail.decay = self.choke;
            }
        }
        // Keep previous strikes ringing, stealing the quietest slot when full.
        let slots = &mut self.tails[voice];
        let slot = slots
            .iter_mut()
            .min_by(|a, b| a.amp.total_cmp(&b.amp))
            .unwrap();
        let layer = ((v * 4.0).round() as usize).min(4);
        *slot = Voice {
            amp: v,
            pos: 0.0,
            data: KIT[voice][layer],
            decay: self.k_amp[voice],
        };
    }

    fn trigger(&mut self, pattern: usize, sig: usize) {
        let (n, fills) = {
            let b = self.pick(pattern, sig);
            (b.len, b.fills)
        };
        let st = self.step;
        let every = match self.kit.fills {
            1 => 8,
            2 => 4,
            3 => 2,
            _ => 0,
        };
        let fills = fills && every > 0;
        let beat = if n == 12 { 3 } else { 4 };
        // bar 4, 8, …: last beat is a fill; the bar after it opens with a crash
        let fill = fills && self.bar % every == 0 && st >= n - beat;
        if fills && self.bar > 1 && self.bar % every == 1 && st == 0 {
            self.hit(CRASH, 0.9);
            self.hit(KICK, 1.0);
            return;
        }
        if fill {
            let k = st - (n - beat);
            match (beat, k) {
                (_, 0) => {
                    self.hit(SNARE, 0.8);
                    self.hit(KICK, 0.8);
                }
                (4, 1) => self.hit(SNARE, 0.6),
                (4, 2) | (3, 1) => self.hit(TOM_HI, 0.85),
                _ => self.hit(TOM_LO, 0.95),
            }
            return;
        }
        let row = self.pick(pattern, sig).steps[st];
        for (voice, vel) in row.iter().enumerate() {
            self.hit(voice, *vel);
        }
    }

    /// Stereo drum bus sample. `sig` is the metronome's time signature (0 4/4, 1 3/4, 2 6/8).
    #[inline]
    pub fn tick(&mut self, bpm: f32, pattern: usize, sig: usize) -> (f32, f32) {
        self.bar_started = false;
        let (n, swing, div) = {
            let b = self.pick(pattern, sig);
            (b.len, b.swing, b.div)
        };
        if n == 0 {
            return self.render();
        }
        if self.step >= n {
            // a shorter groove picked mid-bar: start its bar now
            self.step = 0;
            self.phase = 0.0;
            self.fire = true;
            self.fire_at = 0.0;
            self.downbeat = true;
        }
        if self.downbeat {
            self.downbeat = false;
            self.bar_started = true;
            self.bar += 1;
        }
        let beat = 60.0 / bpm.clamp(30.0, 300.0) as f64 * self.fs as f64;
        let len = if div == 3 {
            beat / 3.0
        } else {
            // swing moves the off-beat 8th: steps 0,1 share `swing` of the beat, steps 2,3 the rest
            let sw = swing.max(0.5 + 0.1667 * self.kit.swing.clamp(0.0, 1.0)) as f64;
            if self.step % 4 < 2 {
                beat * sw / 2.0
            } else {
                beat * (1.0 - sw) / 2.0
            }
        };
        if self.fire && self.phase >= self.fire_at {
            self.fire = false;
            self.trigger(pattern, sig);
        }
        self.phase += 1.0;
        if self.phase >= len {
            self.phase = (self.phase - len).min(len);
            if self.fire {
                // the drift pushed the hits past the step: play them now, never drop them
                self.fire = false;
                self.trigger(pattern, sig);
            }
            self.step = (self.step + 1) % n;
            self.fire = true;
            // up to ~10 ms late at full humanise, never on the downbeat
            let h = self.kit.human.clamp(0.0, 1.0);
            self.fire_at = if self.step == 0 || h <= 0.0 {
                0.0
            } else {
                (0.5 + 0.5 * self.noise()) as f64 * (h * h) as f64 * 0.010 * self.fs as f64
            };
            self.downbeat = self.step == 0;
        }
        self.render()
    }

    #[inline]
    fn render(&mut self) -> (f32, f32) {
        let fs = self.fs;
        let lv = self.kit.levels;
        let tune = self.tune;
        let (mut l, mut r) = (0.0f32, 0.0f32);
        let pan = |x: f32, p: f32, l: &mut f32, r: &mut f32| {
            *l += x * (1.0 - p);
            *r += x * (1.0 + p);
        };
        for (i, slots) in self.tails.iter_mut().enumerate() {
            let speed = if matches!(i, KICK | SNARE | TOM_HI | TOM_LO) {
                tune
            } else {
                1.0
            };
            let step = 44100.0 * speed as f64 / fs as f64;
            let mut sum = 0.0;
            for hit in slots {
                if hit.amp < 1e-5 {
                    continue;
                }
                let j = hit.pos as usize * 2;
                let d = hit.data;
                if j + 3 >= d.len() {
                    hit.amp = 0.0;
                    continue;
                }
                let a = i16::from_le_bytes([d[j], d[j + 1]]) as f32;
                let b = i16::from_le_bytes([d[j + 2], d[j + 3]]) as f32;
                sum += (a + (b - a) * hit.pos.fract() as f32) * hit.amp;
                hit.pos += step;
                hit.amp *= hit.decay;
            }
            let p = [0.0, 0.0, 0.3, 0.3, -0.3, 0.35, -0.3, 0.3][i];
            pan(sum * lv[GROUP[i]] / 32768.0, p, &mut l, &mut r);
        }
        // metronome clicks: a woodblock-like ping
        for (voice, f) in [(CLICK_HI, 1760.0f32), (CLICK, 1320.0)] {
            if self.v[voice].amp > 1e-4 {
                let c = &mut self.v[voice];
                c.pos = (c.pos + (f / fs) as f64).fract();
                let y = (c.pos as f32 * TAU).sin() * c.amp * 0.58;
                c.amp *= self.k_amp[voice];
                pan(y * lv[GROUP[voice]], 0.0, &mut l, &mut r);
            }
        }
        let bus = |x: f32| flush(0.96 * (x * 0.85).tanh());
        (bus(l), bus(r))
    }
}
