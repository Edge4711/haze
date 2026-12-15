//! Sound-quality audit of the PC engine: prints every number `docs/dsp-audit.md` quotes.
//!
//! cargo test --release -p haze-dsp --test audit -- --ignored --nocapture

mod common;

use common::*;
use haze_dsp::blocks::{Amp, Drive, Modulation, DRIVE_MODELS, VOICINGS};
use haze_dsp::fx::{Comp, Echo, Verb};
use haze_dsp::fxunit::FxUnit;
use haze_dsp::{EqKey, Params, P};
use std::sync::Arc;

const SETTLE: usize = 12000;
const N: usize = 65536;

fn drive_out(model: i32, amt: f32, f0: f32) -> Vec<f32> {
    let mut d = Drive::new(FS);
    sine(f0, 0.5, SETTLE + N)
        .into_iter()
        .map(|x| d.tick(x, model, amt, 0.5, 0.5))
        .skip(SETTLE)
        .collect()
}

fn amp_out(v: i32, gain: f32, master: f32, f0: f32) -> Vec<f32> {
    let mut a = Amp::new(FS);
    sine(f0, 0.5, SETTLE + N)
        .into_iter()
        .map(|x| a.tick(x, v, gain, 0.5, 0.5, 0.5, 0.5, 0.5, master, 0.3))
        .skip(SETTLE)
        .collect()
}

fn aliasing() {
    println!("\n## aliasing: inharmonic energy re total, dB (sine 0.5 peak; 1013 Hz / 3109 Hz), full band and below 5 kHz (what a cab passes)");
    for (m, name) in DRIVE_MODELS.iter().enumerate() {
        let (a, b) = (
            drive_out(m as i32, 0.8, 1013.0),
            drive_out(m as i32, 0.8, 3109.0),
        );
        println!(
            "drive {name:<13} amt 0.8   {:7.1} {:7.1}   ≤5k {:7.1} {:7.1}",
            inharmonic_db(&a, 1013.0, 6.0),
            inharmonic_db(&b, 3109.0, 6.0),
            inharmonic_lo_db(&a, 1013.0),
            inharmonic_lo_db(&b, 3109.0)
        );
    }
    for (v, name) in VOICINGS.iter().enumerate() {
        for (g, mst) in [(0.5, 0.5), (1.0, 1.0)] {
            let (a, b) = (
                amp_out(v as i32, g, mst, 1013.0),
                amp_out(v as i32, g, mst, 3109.0),
            );
            println!(
                "amp {name:<13} g {g:.1} m {mst:.1} {:7.1} {:7.1}   ≤5k {:7.1} {:7.1}",
                inharmonic_db(&a, 1013.0, 6.0),
                inharmonic_db(&b, 3109.0, 6.0),
                inharmonic_lo_db(&a, 1013.0),
                inharmonic_lo_db(&b, 3109.0)
            );
        }
    }
}

fn dc() {
    println!("\n## DC: mean / rms of the output, dB (110 Hz sine 0.5 peak)");
    for (v, name) in VOICINGS.iter().enumerate() {
        let y = amp_out(v as i32, 1.0, 1.0, 110.0);
        let mean = y.iter().map(|v| *v as f64).sum::<f64>() / y.len() as f64;
        println!("amp {name:<13} {:7.1}", db(mean / rms(&y)));
    }
    for (m, name) in DRIVE_MODELS.iter().enumerate() {
        let y = drive_out(m as i32, 1.0, 110.0);
        let mean = y.iter().map(|v| *v as f64).sum::<f64>() / y.len() as f64;
        println!("drive {name:<13} {:7.1}", db(mean / rms(&y)));
    }
}

/// Chain with a knob ramped across buffers (as the UI moves it): inharmonic energy of a
/// 220 Hz sine, ramped vs. held at the midpoint.
fn zipper_case(name: &str, setup: &dyn Fn(&Params), set: &dyn Fn(&Params, f32)) {
    let measure = |ramp: bool, at: f32| {
        let p = clean_params();
        p.set(P::AmpVoicing, 1.0);
        setup(&p);
        set(&p, if ramp { 0.0 } else { at });
        let mut c = chain(&p);
        let x = sine(220.0, 0.1, 48000 + 24000);
        let blocks = 24000 / BLOCK;
        let (l, _) = run(&mut c, &x, |b| {
            if ramp && b >= 48000 / BLOCK {
                let t = ((b - 48000 / BLOCK) as f32 / blocks as f32).min(1.0);
                set(&p, t);
            }
        });
        inharmonic_db(&l[48000..], 220.0, 14.0)
    };
    let held = [0.0, 0.5, 1.0]
        .map(|a| measure(false, a))
        .into_iter()
        .fold(f64::MIN, f64::max);
    println!(
        "{name:<22} ramp {:7.1}   held {:7.1}",
        measure(true, 0.0),
        held
    );
}

fn zipper() {
    println!(
        "\n## zipper: inharmonic energy while a knob sweeps 0→1 in 0.5 s, dB re signal (220 Hz)"
    );
    let none = |_: &Params| {};
    zipper_case("amp bass", &none, &|p, t| p.set(P::AmpBass, t));
    zipper_case("amp mid", &none, &|p, t| p.set(P::AmpMid, t));
    zipper_case("amp treble", &none, &|p, t| p.set(P::AmpTreble, t));
    zipper_case("amp presence", &none, &|p, t| p.set(P::AmpPresence, t));
    zipper_case("amp resonance", &none, &|p, t| p.set(P::AmpResonance, t));
    zipper_case("amp gain (smoothed)", &none, &|p, t| p.set(P::AmpGain, t));
    let boost = |p: &Params| {
        p.set(P::DriveOn, 1.0);
        p.set(P::DriveModel, 6.0);
        p.set(P::DriveAmt, 0.0);
    };
    zipper_case("drive level", &boost, &|p, t| p.set(P::DriveLevel, t));
    zipper_case("drive amount", &boost, &|p, t| p.set(P::DriveAmt, t));
    zipper_case("drive tone", &boost, &|p, t| p.set(P::DriveTone, t));
    let dly = |p: &Params| {
        p.set(P::DelayOn, 1.0);
        p.set(P::DelayFeedback, 0.0);
    };
    zipper_case("delay mix", &dly, &|p, t| p.set(P::DelayMix, t));
    zipper_case("delay direct", &dly, &|p, t| p.set(P::DelayDirect, t));
    let rev = |p: &Params| p.set(P::ReverbOn, 1.0);
    zipper_case("reverb mix", &rev, &|p, t| p.set(P::ReverbMix, t));
    let md = |p: &Params| p.set(P::ModOn, 1.0);
    zipper_case("chorus mix", &md, &|p, t| p.set(P::ModMix, t));
    zipper_case("chorus depth", &md, &|p, t| p.set(P::ModDepth, t));
    let trem = |p: &Params| {
        p.set(P::ModOn, 1.0);
        p.set(P::ModType, 3.0);
    };
    zipper_case("tremolo depth", &trem, &|p, t| p.set(P::ModDepth, t));
    let eq = |p: &Params| {
        p.set_i(Params::eq(0, EqKey::On), 1.0);
        p.set_i(Params::eq(0, EqKey::V(2)), 220.0);
        p.set_i(Params::eq(0, EqKey::V(3)), 1.0);
    };
    zipper_case("eq low-mid gain", &eq, &|p, t| {
        p.set_i(Params::eq(0, EqKey::V(4)), -12.0 + 24.0 * t)
    });
    zipper_case("eq level", &eq, &|p, t| {
        p.set_i(Params::eq(0, EqKey::V(10)), -12.0 + 24.0 * t)
    });
    zipper_case("output gain (smoothed)", &none, &|p, t| {
        p.set(P::OutGainDb, -12.0 + 12.0 * t)
    });
}

fn toggles() {
    println!("\n## block switch: 4 kHz high-passed peak in the 25 ms after the switch, dB re signal peak; steady = same measure away from it (196 Hz sine)");
    toggle_case(
        "drive (boost)",
        &|p| {
            p.set(P::DriveModel, 6.0);
            p.set(P::DriveAmt, 0.0);
        },
        P::DriveOn,
    );
    toggle_case("compressor", &|_| {}, P::CompOn);
    toggle_case("chorus", &|_| {}, P::ModOn);
    toggle_case("delay", &|_| {}, P::DelayOn);
    toggle_case("reverb", &|_| {}, P::ReverbOn);
    toggle_case("lo-fi", &|p| p.set(P::PcLofiHiss, 0.0), P::PcLofiOn);
    toggle_case("rhythm tremolo", &|p| p.set(P::PcRhyMode, 2.0), P::PcRhyOn);
    toggle_case("harmonizer", &|p| p.set(P::PitchMidi, 55.0), P::PcHarmOn);
    toggle_case("gate", &|_| {}, P::GateOn);
    toggle_case("cab", &|_| {}, P::CabOn);
    toggle_with(
        "eq",
        &|p| {
            p.set_i(Params::eq(0, EqKey::V(4)), 9.0);
            p.set_i(Params::eq(0, EqKey::V(2)), 200.0);
        },
        &|p, on| p.set_i(Params::eq(0, EqKey::On), on as i32 as f32),
    );
    toggle_with(
        "fx unit (pitch)",
        &|p| {
            p.set_i(Params::fx(0, EqKey::Kind), 2.0);
            for (k, v) in [7.0, 0.8, 0.0, 0.0, 1.0].into_iter().enumerate() {
                p.set_i(Params::fx(0, EqKey::V(k)), v);
            }
        },
        &|p, on| p.set_i(Params::fx(0, EqKey::On), on as i32 as f32),
    );
}

/// Level change of switching a block on, DI riff through the default rig (crunch amp, cab).
fn levels() {
    println!("\n## level change switching a block on, DI riff, RMS dB");
    let base = || {
        let p = Arc::new(Params::default());
        p.set(P::Source, 1.0);
        p.set(P::AmpVoicing, 3.0);
        p
    };
    let rms_of = |p: Arc<Params>| {
        let y = haze_dsp::render_offline(p, FS, 6.0);
        let l: Vec<f32> = y.iter().step_by(2).skip(48000).copied().collect();
        let r: Vec<f32> = y.iter().skip(1).step_by(2).skip(48000).copied().collect();
        (rms(&l).powi(2) + rms(&r).powi(2)).sqrt() / std::f64::consts::SQRT_2
    };
    let off = rms_of(base());
    let case = |name: &str, f: &dyn Fn(&Params)| {
        let p = base();
        f(&p);
        println!("{name:<22} {:+6.1}", db(rms_of(p) / off));
    };
    for (t, n) in ["chorus", "flanger", "phaser", "tremolo", "rotary"]
        .iter()
        .enumerate()
    {
        case(n, &|p| {
            p.set(P::ModOn, 1.0);
            p.set(P::ModType, t as f32);
        });
    }
    case("compressor", &|p| p.set(P::CompOn, 1.0));
    case("compressor post", &|p| {
        p.set(P::CompOn, 1.0);
        p.set(P::CompPre, 0.0);
    });
    case("delay", &|p| p.set(P::DelayOn, 1.0));
    case("reverb", &|p| p.set(P::ReverbOn, 1.0));
    case("eq flat", &|p| p.set_i(Params::eq(0, EqKey::On), 1.0));
    for (m, n) in DRIVE_MODELS.iter().enumerate() {
        case(&format!("drive {n}"), &|p| {
            p.set(P::DriveOn, 1.0);
            p.set(P::DriveModel, m as f32);
        });
    }
}

fn interpolation() {
    println!(
        "\n## modulated delay read: AM of a 10 kHz sine through the wet path, dB peak-to-peak"
    );
    for (name, ty) in [
        ("delay MODULATE", 9),
        ("delay TAPE", 8),
        ("delay ANALOG", 7),
    ] {
        let mut e = Echo::new(FS);
        e.set(ty, 0.0);
        let x = sine(10000.0, 0.25, 48000 * 3);
        let y: Vec<f32> = x
            .iter()
            .map(|v| e.tick(*v, *v, 50.0, 0.0, 1.0, 0.0, 1.0, 1.0).0)
            .collect();
        // ANALOG / TAPE band-limit 10 kHz itself: measure the ripple, not the level
        let w = 48;
        let env: Vec<f64> = y[48000..].chunks(w).map(rms).collect();
        let (mx, mn) = env
            .iter()
            .fold((0f64, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
        println!("{name:<22} {:6.2}", db(mx / mn));
    }
    let mut m = Modulation::new(FS);
    let x = sine(10000.0, 0.25, 48000 * 3);
    // flanger at mix 1 is wet only
    let y: Vec<f32> = x.iter().map(|v| m.tick(*v, 1, 0.5, 1.0, 1.0).0).collect();
    let env: Vec<f64> = y[48000..].chunks(48).map(rms).collect();
    let (mx, mn) = env
        .iter()
        .fold((0f64, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
    println!("{:<22} {:6.2}", "flanger (mix 1)", db(mx / mn));
    let mut m = Modulation::new(FS);
    let y: Vec<f32> = sine(220.0, 0.25, 48000 * 3)
        .iter()
        .map(|v| m.tick(*v, 0, 0.8, 0.5, 0.5).0)
        .collect();
    println!(
        "{:<22} inharmonic {:6.1} dB (220 Hz, pitch wobble excluded ±6 Hz)",
        "chorus",
        inharmonic_db(&y[48000..], 220.0, 6.0)
    );
}

fn reverb() {
    println!("\n## reverb impulse (RT 2 s, density 0.8): echo density 10/30/80 ms after the first arrival, tail top-1% share & max bin, L/R corr");
    for (ty, name) in [
        (1, "room"),
        (3, "hall"),
        (4, "plate"),
        (5, "spring"),
        (6, "modulate"),
    ] {
        let mut v = Verb::new(FS);
        v.set(ty, 2.0, 0.8, 0.0, 0.0);
        let n = 48000 * 3;
        let (l, r): (Vec<f32>, Vec<f32>) = (0..n)
            .map(|i| {
                let x = if i == 0 { 1.0 } else { 0.0 };
                v.tick(x, x, 0.0, 1.0, 0.0)
            })
            .unzip();
        // from the first arrival: a hall has a natural gap before its first reflections
        let pk = peak(&l);
        let onset = l
            .iter()
            .position(|v| v.abs() as f64 > pk * 1e-2)
            .unwrap_or(0);
        let ned: Vec<String> = [0.01, 0.03, 0.08]
            .iter()
            .map(|t| format!("{:4.2}", echo_density(&l, onset + (t * FS) as usize)))
            .collect();
        let s = (0.3 * FS) as usize;
        let (share, mx) = modal_peaks(&l[s..s + 65536]);
        // tail colour: 3–6 kHz over 300 Hz–1 kHz energy, 0.3–1.3 s
        let ps = power_spectrum(&l[s..s + 48000], 65536);
        let hz = FS as f64 / 65536.0;
        let band =
            |a: f64, b: f64| ps[(a / hz) as usize..(b / hz) as usize].iter().sum::<f64>() / (b - a);
        let tilt = pdb(band(3000.0, 6000.0) / band(300.0, 1000.0));
        println!(
            "{name:<10} NED {}  top1% {:5.1}%  max {:5.1} dB  corr {:5.2}  tilt {tilt:6.1} dB",
            ned.join(" "),
            share * 100.0,
            mx,
            correlation(&l[s..], &r[s..])
        );
    }
    let x = noise(65536, 1.0, 3);
    let (share, mx) = modal_peaks(&x);
    println!(
        "{:<10} (white-noise reference)                 top1% {:5.1}%  max {:5.1} dB",
        "noise",
        share * 100.0,
        mx
    );
}

fn comp() {
    println!("\n## compressor THD (sine 0.5 peak, thr −24 dB, 4:1, 10 / 150 ms), dB");
    for f in [82.0, 220.0, 1000.0] {
        let mut c = Comp::new(FS);
        c.set(-24.0, 4.0, 10.0, 150.0, 0.0, 0.0);
        let y: Vec<f32> = sine(f, 0.5, 48000 + N)
            .iter()
            .map(|v| c.tick(*v))
            .skip(48000)
            .collect();
        println!("{f:6.0} Hz   THD {:6.1}", thd_db(&y, f));
    }
}

fn pitch() {
    println!("\n## pitch shifter +7 st: energy off the target harmonics, dB");
    for (name, midi, f0) in [
        ("no note", -1.0, 440.0),
        ("note known", 69.0, 440.0),
        ("note known", 45.0, 110.0),
        ("note known", 76.0, 659.26),
    ] {
        let mut u = FxUnit::new(FS);
        let v = [7.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let y: Vec<f32> = sine(f0, 0.3, 48000 + N)
            .iter()
            .map(|x| u.tick(*x, 2, &v, midi))
            .skip(48000)
            .collect();
        let f = f0 * 2f32.powf(7.0 / 12.0);
        println!(
            "pitch +7 {f0:6.1} Hz {name:<11} {:6.1}",
            inharmonic_db(&y, f, 6.0)
        );
    }
}

fn stereo() {
    println!("\n## stereo: L/R correlation, mono-sum level re L, DI riff wet path");
    for (t, n) in ["chorus", "flanger", "phaser", "tremolo", "rotary"]
        .iter()
        .enumerate()
    {
        let p = Arc::new(Params::default());
        p.set(P::Source, 1.0);
        p.set(P::ModOn, 1.0);
        p.set(P::ModType, t as f32);
        let y = haze_dsp::render_offline(p, FS, 4.0);
        let l: Vec<f32> = y.iter().step_by(2).skip(48000).copied().collect();
        let r: Vec<f32> = y.iter().skip(1).step_by(2).skip(48000).copied().collect();
        let m: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
        println!(
            "{n:<10} corr {:5.2}  mono {:+5.1} dB",
            correlation(&l, &r),
            db(rms(&m) / rms(&l))
        );
    }
}

fn cpu() {
    println!("\n## CPU: µs per 256-sample buffer (5.33 ms budget), DI riff as the input for 3 s, then silence");
    let p = clean_params();
    for (k, v) in [
        (P::DriveOn, 1.0),
        (P::AmpVoicing, 5.0),
        (P::AmpGain, 0.8),
        (P::CabOn, 1.0),
        (P::ModOn, 1.0),
        (P::DelayOn, 1.0),
        (P::ReverbOn, 1.0),
        (P::Delay2On, 1.0),
        (P::CompOn, 1.0),
    ] {
        p.set(k, v);
    }
    let mut c = chain(&p);
    let riff = haze_dsp::di::builtin_riff(FS);
    let mut l = vec![0f32; BLOCK];
    let mut r = vec![0f32; BLOCK];
    let mut t_play = vec![];
    let mut t_sil = vec![];
    for b in 0..(40 * 48000 / BLOCK) {
        let x: Vec<f32> = if b < 3 * 48000 / BLOCK {
            riff[b * BLOCK..(b + 1) * BLOCK].to_vec()
        } else {
            vec![0f32; BLOCK]
        };
        let t = std::time::Instant::now();
        c.process(&x, &mut l, &mut r);
        let us = t.elapsed().as_secs_f64() * 1e6;
        if b > 20 && b < 3 * 48000 / BLOCK {
            t_play.push(us);
        } else if b > 20 * 48000 / BLOCK {
            t_sil.push(us);
        }
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let mut s = t_sil.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "playing mean {:.1} µs; silence 20–40 s mean {:.1} µs ({:+.0} %), p99 {:.1} µs",
        mean(&t_play),
        mean(&t_sil),
        (mean(&t_sil) / mean(&t_play) - 1.0) * 100.0,
        s[s.len() * 99 / 100]
    );
    println!("silence output peak {:.2e}", peak(&l).max(peak(&r)));
}

#[test]
#[ignore]
fn audit() {
    aliasing();
    dc();
    zipper();
    toggles();
    levels();
    interpolation();
    reverb();
    comp();
    pitch();
    stereo();
    cpu();
}

/// Render time of 5 s of the chain, best of 9 (the machine is shared: the minimum is the
/// cost, the rest is other work). `HAZE_BENCH=rig` = a typical high-gain rig, else every
/// block on (the README's `realtime_factor` set).
#[test]
#[ignore]
fn cpu_bench() {
    let rig = std::env::var("HAZE_BENCH")
        .map(|v| v == "rig")
        .unwrap_or(false);
    let p = clean_params();
    if rig {
        for (k, v) in [
            (P::DriveOn, 1.0),
            (P::AmpVoicing, 5.0),
            (P::AmpGain, 0.8),
            (P::CabOn, 1.0),
            (P::ModOn, 1.0),
            (P::DelayOn, 1.0),
            (P::ReverbOn, 1.0),
            (P::GateOn, 1.0),
        ] {
            p.set(k, v);
        }
    } else {
        for (k, v) in [
            (P::DriveOn, 1.0),
            (P::CabOn, 1.0),
            (P::CompOn, 1.0),
            (P::Delay2On, 1.0),
            (P::Delay2Type, 6.0),
            (P::ModOn, 1.0),
            (P::DelayOn, 1.0),
            (P::ReverbOn, 1.0),
            (P::Limiter, 1.0),
            (P::AmpVoicing, 5.0),
            (P::AmpGain, 0.8),
            (P::GateOn, 1.0),
        ] {
            p.set(k, v);
        }
        for slot in 0..haze_dsp::params::EQ_SLOTS {
            p.set_i(Params::eq(slot, EqKey::On), 1.0);
            p.set_i(Params::eq(slot, EqKey::Pre), (slot % 2) as f32);
            p.set_i(Params::eq(slot, EqKey::Kind), (slot == 2) as i32 as f32);
            p.set_i(Params::eq(slot, EqKey::V(0)), 80.0);
            p.set_i(Params::eq(slot, EqKey::V(4)), 4.0);
            p.set_i(Params::eq(slot, EqKey::V(9)), 8000.0);
        }
        for slot in 0..haze_dsp::params::FX_SLOTS {
            p.set_i(Params::fx(slot, EqKey::On), 1.0);
            p.set_i(Params::fx(slot, EqKey::Pre), (slot % 2) as f32);
            p.set_i(Params::fx(slot, EqKey::Kind), 2.0);
            for (k, v) in [7.0, 0.8, -12.0, 0.6, 1.0, 0.5, 20.0, 1.0, 0.0, 0.0]
                .into_iter()
                .enumerate()
            {
                p.set_i(Params::fx(slot, EqKey::V(k)), v);
            }
        }
        p.set(P::PitchMidi, 57.0);
        for k in [
            P::PcHarmOn,
            P::PcRhyOn,
            P::PcShimOn,
            P::PcFrzOn,
            P::PcLofiOn,
        ] {
            p.set(k, 1.0);
        }
        p.set(P::PcHarmV2, -3.0);
    }
    let riff = haze_dsp::di::builtin_riff(FS);
    let x: Vec<f32> = riff.iter().cycle().take(5 * 48000).copied().collect();
    let mut best = f64::MAX;
    for _ in 0..9 {
        let mut c = chain(&p);
        let t = std::time::Instant::now();
        let _ = run(&mut c, &x, |_| {});
        best = best.min(t.elapsed().as_secs_f64());
    }
    println!(
        "{}: {:.2} % of one core (best of 9, 5 s rendered)",
        if rig { "rig" } else { "everything on" },
        best / 5.0 * 100.0
    );
}
