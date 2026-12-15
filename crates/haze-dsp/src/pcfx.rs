//! Effects only the PC engine has, after the patch's own chain: harmonizer in key, rhythmic
//! effects locked to the practice tempo, shimmer reverb, freeze, lo-fi and tape stop.
//!
//! Buffers are allocated in `new`. Freeze, pitch, wow and tape stop keep recording in bypass.

use std::f32::consts::{PI, TAU};

use crate::filters::{flush, Biquad, DelayLine, Fade, Smooth};
use crate::fx::Verb;
use crate::fxunit::{FxUnit, Voice};
use crate::params::{Params, P};

/// Rhythm divisions in beats: 1/4, 1/8, dotted 1/8, 1/16, 1/8 triplet.
pub const DIVS: [f32; 5] = [1.0, 0.5, 0.75, 0.25, 1.0 / 3.0];

/// Values of one buffer, read once per `Chain::process`.
#[derive(Clone, Copy, Default)]
pub struct PcVals {
    pub harm: bool,
    harm_v: [f32; 10],
    pub rhy: bool,
    rhy_mode: i32,
    rhy_beats: f32,
    rhy_mix: f32,
    rhy_amt: f32,
    bpm: f32,
    pub shim: bool,
    shim_mix: f32,
    shim_amt: f32,
    shim_ratio: f32,
    pub frz: bool,
    frz_mix: f32,
    frz_tex: f32,
    pub lofi: bool,
    bits: f32,
    rate: f32,
    wow: f32,
    hiss: f32,
    lofi_mix: f32,
    pub stop: bool,
    stop_time: f32,
}

impl PcVals {
    pub fn read(p: &Params) -> Self {
        let harm_mix = p.get(P::PcHarmMix);
        let v2 = p.get(P::PcHarmV2);
        PcVals {
            harm: p.on(P::PcHarmOn),
            harm_v: [
                p.get(P::PcHarmV1),
                harm_mix,
                v2,
                if v2 != 0.0 { harm_mix * 0.8 } else { 0.0 },
                1.0,
                0.0,
                0.0,
                1.0,
                p.get(P::PcHarmKey),
                p.get(P::PcHarmMinor),
            ],
            rhy: p.on(P::PcRhyOn),
            rhy_mode: p.get(P::PcRhyMode) as i32,
            rhy_beats: DIVS[(p.get(P::PcRhyDiv).max(0.0) as usize).min(DIVS.len() - 1)],
            rhy_mix: p.get(P::PcRhyMix),
            rhy_amt: p.get(P::PcRhyAmt),
            bpm: p.get(P::Bpm).clamp(30.0, 300.0),
            shim: p.on(P::PcShimOn),
            shim_mix: p.get(P::PcShimMix),
            shim_amt: p.get(P::PcShimAmt),
            shim_ratio: 2f32.powf(p.get(P::PcShimPitch) / 12.0),
            frz: p.on(P::PcFrzOn),
            frz_mix: p.get(P::PcFrzMix),
            frz_tex: p.get(P::PcFrzTexture),
            lofi: p.on(P::PcLofiOn),
            bits: p.get(P::PcLofiBits).clamp(2.0, 16.0),
            rate: p.get(P::PcLofiRate).clamp(500.0, 48000.0),
            wow: p.get(P::PcLofiWow),
            hiss: p.get(P::PcLofiHiss),
            lofi_mix: p.get(P::PcLofiMix),
            stop: p.on(P::PcStopOn),
            stop_time: p.get(P::PcStopTime).clamp(0.1, 3.0),
        }
    }
}

const FRZ_LEN: f32 = 2.0;
const GRAINS: usize = 4;
const STOP_LEN: f32 = 3.2;

pub struct PcFx {
    fs: f32,
    harm: FxUnit,
    // rhythm
    rhy_dl: DelayLine,
    beat: f64,
    recorded: usize,
    rhy_mode: i32,
    tap_time: f32,
    next_time: f32,
    tap_blend: Fade,
    rhy_mix: Smooth,
    rhy_amt: Smooth,
    shim_mix: Smooth,
    shim_amt: Smooth,
    frz_mix: Smooth,
    lofi_mix: Smooth,
    wow: Smooth,
    hiss: Smooth,
    gate: f32,
    // shimmer
    verb: Verb,
    shim_dl: DelayLine,
    shim_voice: Voice,
    shim_fb: f32,
    shim_env: f32,
    // freeze
    frz_dl: DelayLine,
    frozen: bool,
    frz_env: f32,
    grain_ph: [f32; GRAINS],
    grain_at: [f32; GRAINS],
    rng: u32,
    // lo-fi
    hold: (f32, f32),
    hold_acc: f32,
    wow_dl: (DelayLine, DelayLine),
    wow_ph: (f32, f32),
    tape: [Biquad; 4],
    hiss_lp: f32,
    // tape stop
    stop_dl: (DelayLine, DelayLine),
    stop_t: f32,
    stop_d: f32,
    stop_env: f32,
    stop_mix: f32,
    /// bypass crossfades of the harmonizer, rhythm and lo-fi
    f_harm: Fade,
    f_rhy: Fade,
    f_lofi: Fade,
}

impl PcFx {
    pub fn new(fs: f32) -> Self {
        let mut tape = [Biquad::new(); 4];
        tape[0].lowpass(5200.0, 0.6, fs);
        tape[1].lowpass(5200.0, 0.6, fs);
        tape[2].highpass(110.0, 0.7, fs);
        tape[3].highpass(110.0, 0.7, fs);
        let mut verb = Verb::new(fs);
        verb.set(3, 6.0, 0.9, 180.0, 9000.0);
        PcFx {
            fs,
            harm: FxUnit::new(fs),
            // Three quarter notes at 30 BPM, plus interpolation neighbours.
            rhy_dl: DelayLine::new((6.0 * fs) as usize + 4),
            recorded: 0,
            rhy_mode: 0,
            tap_time: 0.0,
            next_time: 0.0,
            tap_blend: Fade::new(fs, true),
            rhy_mix: Smooth::new(0.0, 8.0, fs),
            rhy_amt: Smooth::new(0.0, 8.0, fs),
            shim_mix: Smooth::new(0.0, 8.0, fs),
            shim_amt: Smooth::new(0.0, 8.0, fs),
            frz_mix: Smooth::new(0.0, 8.0, fs),
            lofi_mix: Smooth::new(0.0, 8.0, fs),
            wow: Smooth::new(0.0, 30.0, fs),
            hiss: Smooth::new(0.0, 8.0, fs),
            beat: 0.0,
            gate: 1.0,
            verb,
            shim_dl: DelayLine::new((0.12 * fs) as usize),
            shim_voice: Voice::default(),
            shim_fb: 0.0,
            shim_env: 0.0,
            frz_dl: DelayLine::new((FRZ_LEN * fs) as usize),
            frozen: false,
            frz_env: 0.0,
            grain_ph: [0.0, 0.25, 0.5, 0.75],
            grain_at: [0.0; GRAINS],
            rng: 0x9E37_79B9,
            hold: (0.0, 0.0),
            hold_acc: 1.0,
            wow_dl: (
                DelayLine::new((0.05 * fs) as usize),
                DelayLine::new((0.05 * fs) as usize),
            ),
            wow_ph: (0.0, 0.3),
            tape,
            hiss_lp: 0.0,
            stop_dl: (
                DelayLine::new((STOP_LEN * fs) as usize),
                DelayLine::new((STOP_LEN * fs) as usize),
            ),
            stop_t: 0.0,
            stop_d: 0.0,
            stop_env: 1.0,
            stop_mix: 0.0,
            f_harm: Fade::new(fs, false),
            f_rhy: Fade::new(fs, false),
            f_lofi: Fade::new(fs, false),
        }
    }

    pub fn reset(&mut self) {
        self.harm.reset();
        self.rhy_dl.clear();
        self.verb.reset();
        self.shim_dl.clear();
        self.shim_fb = 0.0;
        self.frz_dl.clear();
        self.frozen = false;
        self.frz_env = 0.0;
        self.wow_dl.0.clear();
        self.wow_dl.1.clear();
        self.tape.iter_mut().for_each(Biquad::reset);
        self.hold = (0.0, 0.0);
        self.stop_dl.0.clear();
        self.stop_dl.1.clear();
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    /// Per-buffer settings that cost a filter design (only when they change).
    pub fn prepare(&mut self, v: &PcVals, p: &Params) {
        if v.shim {
            self.verb.set(
                3,
                p.get(P::PcShimDecay).clamp(1.0, 10.0),
                0.9,
                180.0,
                9000.0,
            );
        }
    }

    /// Mono part: the harmonizer, after the cab and before the modulation.
    #[inline]
    pub fn mono(&mut self, x: f32, v: &PcVals, midi: f32) -> f32 {
        if self.f_harm.live(v.harm) {
            self.f_harm.next(v.harm);
            let y = self.harm.tick(x, 2, &v.harm_v, midi);
            self.f_harm.mix(x, y)
        } else {
            self.harm.feed(x);
            x
        }
    }

    /// Restart the rhythm on the drums' bar line.
    pub fn bar(&mut self) {
        self.beat = 0.0;
    }

    /// Stereo part, after the reverb.
    #[inline]
    pub fn stereo(&mut self, mut l: f32, mut r: f32, v: &PcVals) -> (f32, f32) {
        let fs = self.fs;
        let mut v = *v;
        if self.f_rhy.live(v.rhy) {
            if self.f_rhy.v == 0.0 {
                self.rhy_mode = v.rhy_mode;
                self.rhy_mix.v = v.rhy_mix;
                self.rhy_amt.v = v.rhy_amt;
            }
            v.rhy_mix = self.rhy_mix.next(v.rhy_mix);
            v.rhy_amt = self.rhy_amt.next(v.rhy_amt);
            // Pass through dry when changing algorithms, including mid-fade.
            let f = self.f_rhy.next(v.rhy && v.rhy_mode == self.rhy_mode);
            v.rhy_mode = self.rhy_mode;
            let (a, b) = self.rhythm(l, r, &v);
            (l, r) = (l + (a - l) * f, r + (b - r) * f);
        } else {
            self.recorded = 0;
        }
        if v.shim || self.shim_env > 1e-4 {
            v.shim_mix = self.shim_mix.next(v.shim_mix);
            v.shim_amt = self.shim_amt.next(v.shim_amt);
            // the tail keeps ringing after the switch, like a pedal with trails
            let k = 1.0 / (0.02 * fs);
            self.shim_env = if v.shim {
                (self.shim_env + k).min(1.0)
            } else {
                self.shim_env * (1.0 - 1.0 / (3.0 * fs))
            };
            let m = 0.5 * (l + r) * if v.shim { 1.0 } else { 0.0 };
            let (wl, wr) = self
                .verb
                .tick(m + self.shim_fb, m + self.shim_fb, 25.0, 1.0, 0.0);
            self.shim_dl.push(0.5 * (wl + wr));
            let up = self
                .shim_voice
                .tick(&self.shim_dl, v.shim_ratio, 0.05 * fs, 0.0);
            // soft-clipped: the loop can never run away
            self.shim_fb = flush((up * v.shim_amt * 1.8).tanh());
            let g = v.shim_mix * self.shim_env * 1.4;
            l += wl * g;
            r += wr * g;
        }
        if v.frz || self.frz_env > 0.0 {
            (l, r) = self.freeze(l, r, &v);
        } else {
            self.frz_dl.push(0.5 * (l + r));
        }
        if self.f_lofi.live(v.lofi) {
            if self.f_lofi.v == 0.0 {
                self.lofi_mix.v = v.lofi_mix;
                self.wow.v = v.wow;
                self.hiss.v = v.hiss;
            }
            v.lofi_mix = self.lofi_mix.next(v.lofi_mix);
            v.wow = self.wow.next(v.wow);
            v.hiss = self.hiss.next(v.hiss);
            let f = self.f_lofi.next(v.lofi);
            let (a, b) = self.lofi(l, r, &v);
            (l, r) = (l + (a - l) * f, r + (b - r) * f);
        } else {
            // keep the wow lines and the sample-and-hold current for the next switch-on
            self.wow_dl.0.push(l);
            self.wow_dl.1.push(r);
            self.hold = (l, r);
        }
        self.tape_stop(l, r, &v)
    }

    fn rhythm(&mut self, l: f32, r: f32, v: &PcVals) -> (f32, f32) {
        let fs = self.fs;
        self.beat += v.bpm as f64 / (60.0 * fs as f64);
        if self.beat >= 60.0 {
            self.beat -= 60.0;
        }
        let ph = (self.beat / v.rhy_beats as f64).fract() as f32;
        if v.rhy_mode != 0 {
            self.recorded = 0;
        }
        match v.rhy_mode {
            0 => {
                // three taps: one division left, two right, three centre; the last feeds back
                let t = v.rhy_beats * 60.0 / v.bpm * fs;
                // Crossfade fixed taps instead of jumping or bending the note.
                // Finish a running transition before accepting another tempo.
                if self.recorded == 0 {
                    // Cubic interpolation also reads two older samples.
                    self.rhy_dl.push(0.0);
                    self.rhy_dl.push(0.0);
                    self.tap_time = t;
                    self.next_time = t;
                    self.tap_blend.v = 1.0;
                } else if self.tap_blend.v == 1.0 && t != self.next_time {
                    self.tap_time = self.next_time;
                    self.next_time = t;
                    self.tap_blend.v = 0.0;
                }
                let f = self.tap_blend.next(true);
                let read = |d: f32| {
                    // Ignore history from a previous activation without clearing
                    // six seconds of audio in a single callback.
                    if d > self.recorded as f32 {
                        0.0
                    } else {
                        self.rhy_dl.read(d - 1.0)
                    }
                };
                let [a, b, c] = [1.0, 2.0, 3.0].map(|n| {
                    let y = read(n * self.next_time);
                    if f == 1.0 {
                        y
                    } else {
                        y * f + read(n * self.tap_time) * (1.0 - f)
                    }
                });
                self.recorded = self.recorded.saturating_add(1);
                self.rhy_dl
                    .push(flush(0.5 * (l + r) + c * v.rhy_amt * 0.75));
                (
                    l + v.rhy_mix * (a * 0.85 + c * 0.4),
                    r + v.rhy_mix * (b * 0.7 + c * 0.4),
                )
            }
            1 => {
                let on = ph < v.rhy_amt.clamp(0.1, 0.95);
                self.gate += ((on as i32 as f32) - self.gate) / (0.002 * fs);
                let g = 1.0 - v.rhy_mix + v.rhy_mix * self.gate;
                (l * g, r * g)
            }
            _ => {
                // sine tremolo, the right side half a cycle later at full mix: it pans too
                let gl = 1.0 - v.rhy_amt * (0.5 - 0.5 * (ph * TAU).cos());
                let gr = 1.0
                    - v.rhy_amt
                        * (0.5 + 0.5 * (ph * TAU).cos() * (1.0 - 2.0 * v.rhy_mix).max(-1.0));
                let w = v.rhy_mix.min(1.0);
                (l * (1.0 - w + w * gl), r * (1.0 - w + w * gr))
            }
        }
    }

    fn freeze(&mut self, l: f32, r: f32, v: &PcVals) -> (f32, f32) {
        let fs = self.fs;
        if v.frz && !self.frozen {
            self.frozen = true;
            self.grain_ph = [0.0, 0.25, 0.5, 0.75];
            self.grain_at = [0.55 * fs, 0.65 * fs, 0.75 * fs, 0.85 * fs];
            self.frz_mix.v = v.frz_mix;
        }
        if self.frozen {
            self.frz_env = if v.frz {
                (self.frz_env + 1.0 / (0.35 * fs)).min(1.0)
            } else {
                self.frz_env - 1.0 / (1.5 * fs)
            };
        }
        if self.frz_env <= 0.0 {
            // released and faded out: record again
            self.frz_env = 0.0;
            self.frozen = false;
            self.frz_dl.push(0.5 * (l + r));
            return (l, r);
        }
        // four Hann grains a quarter apart, each from a random spot of the last second,
        // detuned by a few cents so the pad breathes instead of buzzing
        let glen = (0.12 + 0.38 * v.frz_tex.clamp(0.0, 1.0)) * fs;
        // Texture changes the window speed. Keep each read head on its
        // trajectory until its Hann weight reaches zero. Even a grain stretched
        // to the maximum length must finish inside the recorded history.
        const DETUNE: [f32; GRAINS] = [1.0, 1.0019, 0.9981, 1.0007];
        let mut step = 1.0 / glen;
        for g in 0..GRAINS {
            if self.grain_at[g] < 0.51 * fs {
                step = step
                    .max((1.0 - self.grain_ph[g]) * DETUNE[g] / (self.grain_at[g] - 4.0).max(1.0));
            }
        }
        let (mut gl, mut gr) = (0.0, 0.0);
        for g in 0..GRAINS {
            self.grain_ph[g] += step;
            if self.grain_ph[g] >= 1.0 {
                self.grain_ph[g] -= 1.0;
                self.grain_at[g] = glen + 0.03 * fs + self.rand() * (0.95 * fs - glen);
            }
            self.grain_at[g] -= DETUNE[g];
            let w = (PI * self.grain_ph[g]).sin();
            let s = self.frz_dl.read(self.grain_at[g]) * w * w;
            if g % 2 == 0 {
                gl += s * 0.8;
                gr += s * 0.2;
            } else {
                gl += s * 0.2;
                gr += s * 0.8;
            }
        }
        let k = self.frz_mix.next(v.frz_mix) * self.frz_env * 0.9;
        (l + gl * k, r + gr * k)
    }

    fn lofi(&mut self, l: f32, r: f32, v: &PcVals) -> (f32, f32) {
        let fs = self.fs;
        self.hold_acc += (v.rate / fs).min(1.0);
        if self.hold_acc >= 1.0 {
            self.hold_acc -= 1.0;
            self.hold = (l, r);
        }
        let q = 2f32.powf(v.bits - 1.0);
        let crush = |x: f32| (x * q).round() / q;
        let (cl, cr) = (crush(self.hold.0), crush(self.hold.1));
        // cassette: wow 0.5 Hz, flutter 7 Hz, band-limited, hiss
        self.wow_ph.0 = (self.wow_ph.0 + 0.5 / fs).fract();
        self.wow_ph.1 = (self.wow_ph.1 + 7.0 / fs).fract();
        let d = (0.012
            + v.wow
                * (0.0035 * (self.wow_ph.0 * TAU).sin() + 0.0004 * (self.wow_ph.1 * TAU).sin()))
            * fs;
        self.wow_dl.0.push(cl);
        self.wow_dl.1.push(cr);
        let (wl, wr) = (self.wow_dl.0.read(d), self.wow_dl.1.read(d));
        let n = self.rand() * 2.0 - 1.0;
        self.hiss_lp += (n - self.hiss_lp) * 0.35;
        let h = self.hiss_lp * v.hiss * 0.004;
        let (a, b) = (self.tape[0].tick(wl), self.tape[1].tick(wr));
        let tl = self.tape[2].tick(a) + h;
        let tr = self.tape[3].tick(b) + h;
        let m = v.lofi_mix;
        (l * (1.0 - m) + tl * m, r * (1.0 - m) + tr * m)
    }

    fn tape_stop(&mut self, l: f32, r: f32, v: &PcVals) -> (f32, f32) {
        let fs = self.fs;
        self.stop_dl.0.push(l);
        self.stop_dl.1.push(r);
        let step = 1.0 / (0.025 * fs);
        if v.stop {
            // At the first sample both heads coincide. A retrigger during
            // release reverses the crossfade without jumping to the tape.
            self.stop_mix = if self.stop_mix == 0.0 {
                1.0
            } else {
                (self.stop_mix + step).min(1.0)
            };
        } else {
            if self.stop_mix == 0.0 {
                return (l, r);
            }
            self.stop_mix = (self.stop_mix - step).max(0.0);
            if self.stop_mix == 0.0 {
                self.stop_d = 0.0;
                self.stop_t = 0.0;
                self.stop_env = 1.0;
                return (l, r);
            }
        }
        // Keep winding down through release, even when released during the
        // final 10 ms fade to silence. The live crossfade is independent.
        let mut tape = (0.0, 0.0);
        if self.stop_env > 0.0 {
            self.stop_t = (self.stop_t + 1.0 / (v.stop_time * fs)).min(1.0);
            let speed = (1.0 - self.stop_t).powf(1.6);
            self.stop_d += 1.0 - speed;
            if self.stop_t >= 1.0 {
                self.stop_env = (self.stop_env - 1.0 / (0.01 * fs)).max(0.0);
            }
            tape = (
                self.stop_dl.0.read(self.stop_d),
                self.stop_dl.1.read(self.stop_d),
            );
        }
        let wet = self.stop_env * self.stop_mix;
        let dry = 1.0 - self.stop_mix;
        (tape.0 * wet + l * dry, tape.1 * wet + r * dry)
    }
}
