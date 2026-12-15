//! Measurement helpers shared by the sound-quality audit and its regression tests.
//! Everything works on plain sample vectors; spectra come from `realfft` in f64.

#![allow(dead_code)]

use haze_dsp::chain::Chain;
use haze_dsp::{Meters, Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub const FS: f32 = 48000.0;
pub const BLOCK: usize = 256;

pub fn db(x: f64) -> f64 {
    20.0 * (x.abs() + 1e-30).log10()
}

pub fn pdb(p: f64) -> f64 {
    10.0 * (p + 1e-30).log10()
}

pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

pub fn sine(f: f32, amp: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| amp * (std::f64::consts::TAU * f as f64 * i as f64 / FS as f64).sin() as f32)
        .collect()
}

pub fn noise(n: usize, amp: f32, seed: u32) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            amp * ((s as f32 / u32::MAX as f32) * 2.0 - 1.0)
        })
        .collect()
}

/// Power spectrum (|X|², one-sided, `n/2+1` bins) of `x` under a 4-term Blackman-Harris
/// window (side lobes −92 dB), zero-padded to `n`.
pub fn power_spectrum(x: &[f32], n: usize) -> Vec<f64> {
    let mut planner = realfft::RealFftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(n);
    let m = x.len().min(n);
    let mut buf = vec![0f64; n];
    for (i, b) in buf.iter_mut().enumerate().take(m) {
        let t = 2.0 * PI * i as f64 / (m - 1) as f64;
        let w = 0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos();
        *b = x[i] as f64 * w;
    }
    let mut out = fft.make_output_vec();
    fft.process(&mut buf, &mut out).unwrap();
    out.iter().map(|c| c.norm_sqr()).collect()
}

/// Energy outside the harmonics of `f0` (and outside DC .. 20 Hz), in dB relative to the
/// whole signal: aliasing, intermodulation and noise. Harmonics are ±`guard` Hz wide.
pub fn inharmonic_db(x: &[f32], f0: f32, guard: f32) -> f64 {
    let n = 65536;
    let p = power_spectrum(x, n);
    let hz = FS as f64 / n as f64;
    let (mut total, mut bad) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        let f = k as f64 * hz;
        if !(20.0..20000.0).contains(&f) {
            continue;
        }
        total += v;
        let h = (f / f0 as f64).round();
        let harmonic = h >= 1.0 && (f - h * f0 as f64).abs() <= guard as f64;
        if !harmonic {
            bad += v;
        }
    }
    pdb(bad / total.max(1e-30))
}

/// Like `inharmonic_db`, counting only the inharmonic energy below 5 kHz (the band a guitar
/// cab passes), still relative to the whole signal.
pub fn inharmonic_lo_db(x: &[f32], f0: f32) -> f64 {
    let n = 65536;
    let p = power_spectrum(x, n);
    let hz = FS as f64 / n as f64;
    let (mut total, mut bad) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        let f = k as f64 * hz;
        if !(20.0..20000.0).contains(&f) {
            continue;
        }
        total += v;
        let h = (f / f0 as f64).round();
        if f < 5000.0 && !(h >= 1.0 && (f - h * f0 as f64).abs() <= 6.0) {
            bad += v;
        }
    }
    pdb(bad / total.max(1e-30))
}

/// Total harmonic distortion (harmonics 2..10 over the fundamental), dB.
pub fn thd_db(x: &[f32], f0: f32) -> f64 {
    let n = 65536;
    let p = power_spectrum(x, n);
    let hz = FS as f64 / n as f64;
    let band = |f: f64| -> f64 {
        let c = (f / hz).round() as usize;
        p[c.saturating_sub(6)..(c + 7).min(p.len())].iter().sum()
    };
    let fund = band(f0 as f64);
    let harm: f64 = (2..=10)
        .map(|h| h as f64 * f0 as f64)
        .filter(|f| *f < 20000.0)
        .map(band)
        .sum();
    pdb(harm / fund)
}

/// 4th-order (two cascaded 2nd-order Butterworth) high-pass in f64, for click detection.
pub fn highpass(x: &[f32], fc: f64) -> Vec<f32> {
    let mut y: Vec<f64> = x.iter().map(|v| *v as f64).collect();
    for _ in 0..2 {
        let w = 2.0 * PI * fc / FS as f64;
        let (c, s) = (w.cos(), w.sin());
        let al = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + al;
        let (b0, b1, b2) = ((1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0);
        let (a1, a2) = (-2.0 * c / a0, (1.0 - al) / a0);
        let (mut z1, mut z2) = (0.0, 0.0);
        for v in y.iter_mut() {
            let o = b0 * *v + z1;
            z1 = b1 * *v - a1 * o + z2;
            z2 = b2 * *v - a2 * o;
            *v = o;
        }
    }
    y.into_iter().map(|v| v as f32).collect()
}

pub fn peak(x: &[f32]) -> f64 {
    x.iter().fold(0f64, |a, v| a.max(v.abs() as f64))
}

/// A chain with every helper that adapts to the input switched off: no hum notch, no auto
/// level, no gate, no cab, no limiter, unity output. The amp is always in the chain; it is set
/// to the clean voicing at low gain unless the caller changes it.
pub fn clean_params() -> Arc<Params> {
    let p = Arc::new(Params::default());
    for (k, v) in [
        (P::Source, 0.0),
        (P::InputAuto, 0.0),
        (P::HumHz, 0.0),
        (P::GateOn, 0.0),
        (P::CabOn, 0.0),
        (P::Limiter, 0.0),
        (P::OutGainDb, 0.0),
        (P::AmpVoicing, 0.0),
        (P::AmpGain, 0.0),
        (P::AmpSag, 0.0),
    ] {
        p.set(k, v);
    }
    p
}

pub fn chain(p: &Arc<Params>) -> Chain {
    Chain::new(FS, p.clone(), Arc::new(Meters::default()), None).0
}

/// Run `input` through `c` in `BLOCK`-sample buffers, calling `before(block_index)` ahead of
/// each buffer (where a test moves a knob). Returns (left, right).
pub fn run(c: &mut Chain, input: &[f32], mut before: impl FnMut(usize)) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0f32; input.len()];
    let mut r = vec![0f32; input.len()];
    for (b, (i, (ol, or))) in input
        .chunks(BLOCK)
        .zip(l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)))
        .enumerate()
    {
        before(b);
        c.process(i, ol, or);
    }
    (l, r)
}

/// Pearson correlation of two channels.
pub fn correlation(a: &[f32], b: &[f32]) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += *x as f64 * *y as f64;
        aa += (*x as f64).powi(2);
        bb += (*y as f64).powi(2);
    }
    ab / (aa * bb).sqrt().max(1e-30)
}

/// Normalised echo density (Abel & Huang): share of samples more than one standard deviation
/// out in a 20 ms window, over the Gaussian share (0.3173). 1 = fully diffuse.
pub fn echo_density(x: &[f32], at: usize) -> f64 {
    let w = (0.02 * FS) as usize;
    let s = &x[at.saturating_sub(w / 2)..(at + w / 2).min(x.len())];
    let sd = rms(s);
    let out = s.iter().filter(|v| (v.abs() as f64) > sd).count() as f64;
    out / s.len() as f64 / 0.3173
}

/// Ringing of a reverb tail: spectrum of `x` whitened by its own 1/6-octave average, then
/// (share of the energy in the strongest 1 % of bins, strongest bin over the local mean in
/// dB), 200 Hz .. 8 kHz. Gaussian noise gives ~5.6 % and ~+10 dB; metallic modes push both up.
pub fn modal_peaks(x: &[f32]) -> (f64, f64) {
    let n = 65536;
    let p = power_spectrum(x, n);
    let hz = FS as f64 / n as f64;
    let lo = (200.0 / hz) as usize;
    let hi = (8000.0 / hz) as usize;
    let mut white = Vec::with_capacity(hi - lo);
    for k in lo..hi {
        let half = ((k as f64) * 0.06).max(4.0) as usize;
        let s = &p[k - half..=k + half];
        let mean = s.iter().sum::<f64>() / s.len() as f64;
        white.push(p[k] / mean.max(1e-30));
    }
    let total: f64 = white.iter().sum();
    let mut sorted = white.clone();
    sorted.sort_by(|a, b| b.partial_cmp(a).unwrap());
    let top: f64 = sorted[..sorted.len() / 100].iter().sum();
    (top / total, pdb(sorted[0]))
}

/// Click of switching a block on (at 1 s) and off again (at 2 s): peak of the 4 kHz
/// high-passed output in the 25 ms after the switch, dB over the louder of the same measure in
/// steady state before and after it (0 or below = no click). 196 Hz sine, clean amp.
pub fn toggle_case(name: &str, setup: &dyn Fn(&Params), flag: P) -> (f64, f64) {
    toggle_with(name, setup, &|p, on| p.set(flag, on as i32 as f32))
}

pub fn toggle_with(
    name: &str,
    setup: &dyn Fn(&Params),
    flip: &dyn Fn(&Params, bool),
) -> (f64, f64) {
    let p = clean_params();
    setup(&p);
    flip(&p, false);
    let mut c = chain(&p);
    let x = sine(196.0, 0.1, 48000 * 3);
    let (on_at, off_at) = (48000 / BLOCK, 96000 / BLOCK);
    let (l, _) = run(&mut c, &x, |b| {
        if b == on_at {
            flip(&p, true);
        }
        if b == off_at {
            flip(&p, false);
        }
    });
    let hp = highpass(&l, 4000.0);
    let pk = peak(&l);
    // (burst, steady) re the signal peak
    let m = |t: usize| {
        (
            db(peak(&hp[t - 64..t + 1200]) / pk),
            db(peak(&hp[t - 14400..t - 2400]).max(peak(&hp[t + 7200..t + 19200])) / pk),
        )
    };
    let (on, off) = (m(on_at * BLOCK), m(off_at * BLOCK));
    println!(
        "{name:<22} on {:6.1} (steady {:6.1})   off {:6.1} (steady {:6.1})",
        on.0, on.1, off.0, off.1
    );
    (on.0, off.0)
}
