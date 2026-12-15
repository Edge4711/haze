//! Sound-quality regressions: the measurable fixes of `docs/dsp-audit.md` (aliasing, clicks on
//! block switches, zipper noise, interpolation, reverb modes, pitch-shifter grains, denormals,
//! trails). Thresholds sit a few dB past the measured values, far from the old ones.

mod common;

use common::*;
use haze_dsp::blocks::{Amp, Drive};
use haze_dsp::filters::{DelayLine, HalfBand, NoDenormals, Oversampler4};
use haze_dsp::fx::{Echo, Verb};
use haze_dsp::fxunit::FxUnit;
use haze_dsp::{EqKey, Params, P};

const SETTLE: usize = 12000;
const N: usize = 65536;

fn amp_alias(v: i32, gain: f32, master: f32, f0: f32) -> f64 {
    let mut a = Amp::new(FS);
    let y: Vec<f32> = sine(f0, 0.5, SETTLE + N)
        .into_iter()
        .map(|x| a.tick(x, v, gain, 0.5, 0.5, 0.5, 0.5, 0.5, master, 0.3))
        .skip(SETTLE)
        .collect();
    inharmonic_db(&y, f0, 6.0)
}

fn drive_alias(model: i32, f0: f32) -> f64 {
    let mut d = Drive::new(FS);
    let y: Vec<f32> = sine(f0, 0.5, SETTLE + N)
        .into_iter()
        .map(|x| d.tick(x, model, 0.8, 0.5, 0.5))
        .skip(SETTLE)
        .collect();
    inharmonic_db(&y, f0, 6.0)
}

#[test]
fn high_gain_amp_does_not_alias() {
    // was −19 dB (Modern Metal, gain and master full, 3.1 kHz): an inharmonic haze on high notes
    for v in 3..=6 {
        for (g, m) in [(0.5, 0.5), (1.0, 1.0)] {
            let a = amp_alias(v, g, m, 3109.0);
            assert!(
                a < -50.0,
                "voicing {v} gain {g} master {m}: aliasing {a:.1} dB"
            );
        }
    }
    let a = amp_alias(1, 1.0, 1.0, 3109.0);
    assert!(
        a < -65.0,
        "clean voicing pushed: aliasing {a:.1} dB (was −25)"
    );
}

#[test]
fn hard_clipping_drives_do_not_alias() {
    // RAT / Metal Zone clip hard: −31 dB before anti-derivative anti-aliasing
    for (m, limit) in [(0, -65.0), (3, -60.0), (4, -40.0), (5, -60.0)] {
        let a = drive_alias(m, 3109.0);
        assert!(a < limit, "drive {m}: aliasing {a:.1} dB, limit {limit}");
    }
}

#[test]
fn oversampler_is_flat_and_rejects_images() {
    let mut o = Oversampler4::new(FS);
    for f in [100.0, 1000.0, 10000.0, 18000.0] {
        let y: Vec<f32> = sine(f, 0.5, 24000)
            .into_iter()
            .map(|x| o.process(x, |u| u))
            .collect();
        let g = db(rms(&y[12000..]) / (0.5 / 2f64.sqrt()));
        assert!(g.abs() < 0.1, "{f} Hz: {g:.2} dB through the oversampler");
    }
    // first half-band as a decimator at 96 kHz: everything that would fold below 20 kHz
    let t = 0.25 - 20000.0 / 96000.0;
    for f in [0.29, 0.35, 0.45] {
        let mut h: HalfBand<8> = HalfBand::new(t);
        let x: Vec<f32> = (0..80000)
            .map(|i| (std::f64::consts::TAU * f * i as f64).sin() as f32)
            .collect();
        let y: Vec<f32> = x.chunks(2).map(|c| h.down(c[0], c[1])).collect();
        let a = db(rms(&y[20000..]) * 2f64.sqrt());
        assert!(a < -90.0, "half-band at {f}·fs: {a:.1} dB");
    }
}

#[test]
fn switching_blocks_does_not_click() {
    // 4 kHz high-passed peak in the 25 ms after the switch, dB re the signal peak, on a clean
    // 196 Hz sine; a hard cut measured −14 to −30 dB
    let cases: [(&str, &dyn Fn(&Params), P); 6] = [
        ("cab", &|_: &Params| {}, P::CabOn),
        (
            "drive",
            &|p: &Params| {
                p.set(P::DriveModel, 6.0);
                p.set(P::DriveAmt, 0.0);
            },
            P::DriveOn,
        ),
        ("compressor", &|_: &Params| {}, P::CompOn),
        ("chorus", &|_: &Params| {}, P::ModOn),
        ("delay", &|_: &Params| {}, P::DelayOn),
        ("reverb", &|_: &Params| {}, P::ReverbOn),
    ];
    for (name, setup, flag) in cases {
        let (on, off) = toggle_case(name, setup, flag);
        assert!(
            on < -55.0 && off < -55.0,
            "{name}: switch on {on:.1} dB, off {off:.1} dB"
        );
    }
    let (on, off) = toggle_case("harmonizer", &|p| p.set(P::PitchMidi, 55.0), P::PcHarmOn);
    assert!(
        on < -55.0 && off < -55.0,
        "harmonizer: on {on:.1} dB, off {off:.1} dB"
    );
    let (on, off) = toggle_with(
        "eq",
        &|p| {
            p.set_i(Params::eq(0, EqKey::V(4)), 9.0);
            p.set_i(Params::eq(0, EqKey::V(2)), 200.0);
        },
        &|p, on| p.set_i(Params::eq(0, EqKey::On), on as i32 as f32),
    );
    assert!(
        on < -55.0 && off < -55.0,
        "eq: on {on:.1} dB, off {off:.1} dB"
    );
    let (on, off) = toggle_with(
        "pitch unit",
        &|p| {
            p.set_i(Params::fx(0, EqKey::Kind), 2.0);
            for (k, v) in [7.0, 0.8, 0.0, 0.0, 1.0].into_iter().enumerate() {
                p.set_i(Params::fx(0, EqKey::V(k)), v);
            }
        },
        &|p, on| p.set_i(Params::fx(0, EqKey::On), on as i32 as f32),
    );
    assert!(
        on < -55.0 && off < -55.0,
        "pitch unit: on {on:.1} dB, off {off:.1} dB"
    );
}

#[test]
fn switching_level_neutral_blocks_keeps_the_level() {
    // DI riff through the default crunch rig: blocks voiced for unity stay within 1 dB
    let base = || {
        let p = std::sync::Arc::new(Params::default());
        p.set(P::Source, 1.0);
        p.set(P::AmpVoicing, 3.0);
        p
    };
    let level = |p: std::sync::Arc<Params>| {
        let y = haze_dsp::render_offline(p, FS, 5.0);
        rms(&y[96000..])
    };
    let off = level(base());
    let cases: [(&str, &dyn Fn(&Params)); 6] = [
        ("chorus", &|p: &Params| p.set(P::ModOn, 1.0)),
        ("tremolo", &|p: &Params| {
            p.set(P::ModOn, 1.0);
            p.set(P::ModType, 3.0);
        }),
        ("compressor", &|p: &Params| p.set(P::CompOn, 1.0)),
        ("delay", &|p: &Params| p.set(P::DelayOn, 1.0)),
        ("reverb", &|p: &Params| p.set(P::ReverbOn, 1.0)),
        ("flat eq", &|p: &Params| {
            p.set_i(Params::eq(0, EqKey::On), 1.0)
        }),
    ];
    for (name, f) in cases {
        let p = base();
        f(&p);
        let d = db(level(p) / off);
        assert!(d.abs() < 1.0, "{name}: {d:+.1} dB on switching it on");
    }
}

#[test]
fn knob_sweeps_do_not_zipper() {
    // inharmonic energy of a 220 Hz sine while a knob sweeps 0 → 1 in 0.5 s (it was stepped
    // once per buffer: −39 to −45 dB)
    let sweep = |setup: &dyn Fn(&Params), set: &dyn Fn(&Params, f32)| {
        let p = clean_params();
        p.set(P::AmpVoicing, 1.0);
        setup(&p);
        set(&p, 0.0);
        let mut c = chain(&p);
        let x = sine(220.0, 0.1, 72000);
        let (l, _) = run(&mut c, &x, |b| {
            if b >= 48000 / BLOCK {
                set(
                    &p,
                    ((b - 48000 / BLOCK) as f32 / (24000 / BLOCK) as f32).min(1.0),
                );
            }
        });
        inharmonic_db(&l[48000..], 220.0, 14.0)
    };
    let none = |_: &Params| {};
    let boost = |p: &Params| {
        p.set(P::DriveOn, 1.0);
        p.set(P::DriveModel, 6.0);
        p.set(P::DriveAmt, 0.0);
    };
    let dly = |p: &Params| {
        p.set(P::DelayOn, 1.0);
        p.set(P::DelayFeedback, 0.0);
    };
    let eq = |p: &Params| p.set_i(Params::eq(0, EqKey::On), 1.0);
    let md = |p: &Params| p.set(P::ModOn, 1.0);
    let cases: [(&str, &dyn Fn(&Params), &dyn Fn(&Params, f32)); 7] = [
        ("amp bass", &none, &|p: &Params, t| p.set(P::AmpBass, t)),
        ("amp treble", &none, &|p: &Params, t| p.set(P::AmpTreble, t)),
        ("drive level", &boost, &|p: &Params, t| {
            p.set(P::DriveLevel, t)
        }),
        ("delay direct", &dly, &|p: &Params, t| {
            p.set(P::DelayDirect, t)
        }),
        ("eq level", &eq, &|p: &Params, t| {
            p.set_i(Params::eq(0, EqKey::V(10)), -12.0 + 24.0 * t)
        }),
        ("chorus depth", &md, &|p: &Params, t| p.set(P::ModDepth, t)),
        ("eq gain", &eq, &|p: &Params, t| {
            p.set_i(Params::eq(0, EqKey::V(1)), -12.0 + 24.0 * t)
        }),
    ];
    for (name, setup, set) in cases {
        let z = sweep(setup, set);
        assert!(z < -52.0, "{name}: {z:.1} dB of zipper while sweeping");
    }
}

#[test]
fn modulated_delay_reads_keep_the_top_end() {
    // 10 kHz through the MODULATE delay: linear interpolation swung it 2 dB peak-to-peak
    let mut e = Echo::new(FS);
    e.set(9, 0.0);
    let y: Vec<f32> = sine(10000.0, 0.25, 96000)
        .iter()
        .map(|v| e.tick(*v, *v, 50.0, 0.0, 1.0, 0.0, 1.0, 1.0).0)
        .collect();
    let env: Vec<f64> = y[48000..].chunks(48).map(rms).collect();
    let (mx, mn) = env
        .iter()
        .fold((0f64, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
    assert!(db(mx / mn) < 1.0, "AM {:.2} dB", db(mx / mn));
    // a fractional read of a sine stays on the sine
    let mut d = DelayLine::new(1024);
    let x = sine(3000.0, 1.0, 2000);
    for v in &x {
        d.push(*v);
    }
    let w = std::f64::consts::TAU * 3000.0 / FS as f64;
    for frac in [0.25f32, 0.5, 0.75] {
        let got = d.read(100.0 + frac) as f64;
        let want = (w * (1999.0 - 100.0 - frac as f64)).sin();
        assert!(
            (got - want).abs() < 0.01,
            "read at {frac}: {got:.4} vs {want:.4}"
        );
    }
}

#[test]
fn reverb_tails_do_not_ring() {
    // share of a 2 s tail's energy in its strongest 1 % of spectrum bins (white noise 5.5 %);
    // the old lines measured 12.3 % (room) and 15.9 % (spring)
    for (ty, limit) in [(1, 11.0), (3, 10.0), (4, 10.5), (5, 12.5), (6, 9.0)] {
        let mut v = Verb::new(FS);
        v.set(ty, 2.0, 0.8, 0.0, 0.0);
        let l: Vec<f32> = (0..48000 * 2)
            .map(|i| v.tick(if i == 0 { 1.0 } else { 0.0 }, 0.0, 0.0, 1.0, 0.0).0)
            .collect();
        let s = (0.3 * FS) as usize;
        let (share, _) = modal_peaks(&l[s..s + N]);
        assert!(
            share * 100.0 < limit,
            "type {ty}: {:.1} % in the top 1 % of bins",
            share * 100.0
        );
    }
}

#[test]
fn pitch_shifter_locks_to_the_note() {
    // +7 semitones on a held note: the grain crossfade combed it to −25 dB of junk
    for (midi, f0) in [
        (45.0, 110.0),
        (69.0, 440.0),
        (76.0, 659.26),
        (-1.0, 110.0),
        (-1.0, 440.0),
        (-1.0, 659.26),
    ] {
        let mut u = FxUnit::new(FS);
        let v = [7.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let y: Vec<f32> = sine(f0, 0.3, 48000 + N)
            .iter()
            .map(|x| u.tick(*x, 2, &v, midi))
            .skip(48000)
            .collect();
        let junk = inharmonic_db(&y, f0 * 2f32.powf(7.0 / 12.0), 6.0);
        println!("{midi} MIDI {f0} Hz: {junk:.1} dB");
        assert!(junk < -45.0, "{f0} Hz: {junk:.1} dB off the shifted note");
    }
}

#[test]
fn denormals_are_flushed_in_the_callback() {
    let tiny = std::hint::black_box(1e-38f32);
    let k = std::hint::black_box(1e-3f32);
    assert!(tiny * k != 0.0, "this target has subnormals to begin with");
    {
        let _g = NoDenormals::new();
        if cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
            assert_eq!(
                std::hint::black_box(tiny) * std::hint::black_box(k),
                0.0,
                "FTZ inside the guard"
            );
        }
    }
    assert!(
        std::hint::black_box(tiny) * std::hint::black_box(k) != 0.0,
        "mode restored after the guard"
    );
}

#[test]
fn delay_and_reverb_ring_on_after_switching_off_then_stop() {
    let p = clean_params();
    p.set(P::DelayOn, 1.0);
    p.set(P::ReverbOn, 1.0);
    let mut c = chain(&p);
    let mut x = sine(330.0, 0.3, 48000 * 12);
    for v in x[48000..].iter_mut() {
        *v = 0.0;
    }
    let off_at = 48000 / BLOCK;
    let (l, r) = run(&mut c, &x, |b| {
        if b == off_at {
            p.set(P::DelayOn, 0.0);
            p.set(P::ReverbOn, 0.0);
        }
    });
    assert!(l.iter().chain(r.iter()).all(|v| v.is_finite()));
    // trails: the echoes and the tail of what was played go on after the switch
    let tail = rms(&l[48000 + 4800..48000 + 48000]);
    assert!(tail > 1e-3, "tail cut at the switch ({tail:.2e})");
    // and the blocks stop once it has died: silence in, exact silence out
    assert!(
        peak(&l[48000 * 11..]) == 0.0 && peak(&r[48000 * 11..]) == 0.0,
        "still running after the tail"
    );
}

#[test]
fn full_chain_stays_finite_under_abuse() {
    // every block on, extreme settings, loud noise, then silence: no NaN, no inf
    let p = clean_params();
    for (k, v) in [
        (P::DriveOn, 1.0),
        (P::DriveAmt, 1.0),
        (P::DriveModel, 4.0),
        (P::AmpVoicing, 6.0),
        (P::AmpGain, 1.0),
        (P::AmpMaster, 1.0),
        (P::CabOn, 1.0),
        (P::CompOn, 1.0),
        (P::ModOn, 1.0),
        (P::ModType, 1.0),
        (P::ModDepth, 1.0),
        (P::DelayOn, 1.0),
        (P::DelayFeedback, 1.0),
        (P::Delay2On, 1.0),
        (P::Delay2Type, 8.0),
        (P::Delay2Feedback, 1.0),
        (P::ReverbOn, 1.0),
        (P::ReverbTime, 10.0),
        (P::PcShimOn, 1.0),
        (P::PcShimAmt, 1.0),
        (P::PcHarmOn, 1.0),
        (P::PcLofiOn, 1.0),
        (P::Limiter, 1.0),
    ] {
        p.set(k, v);
    }
    let mut c = chain(&p);
    let mut x = noise(48000 * 8, 1.0, 7);
    for v in x[48000 * 4..].iter_mut() {
        *v = 0.0;
    }
    let (l, r) = run(&mut c, &x, |b| {
        // knobs thrown around while it plays
        p.set(P::AmpBass, (b % 7) as f32 / 6.0);
        p.set(P::ModDepth, (b % 5) as f32 / 4.0);
    });
    assert!(l
        .iter()
        .chain(r.iter())
        .all(|v| v.is_finite() && v.abs() <= 1.0));
}

#[test]
fn sparse_echoes_survive_bypass_before_the_first_repeat() {
    for (on, time) in [
        (P::DelayOn, P::DelayMs),
        (P::Delay2On, P::Delay2Ms),
        (P::ReverbOn, P::ReverbPreMs),
    ] {
        let p = clean_params();
        p.set(on, 1.0);
        p.set(time, 300.0);
        let mut c = chain(&p);
        let mut x = vec![0.0; 48000];
        x[4800..6000].copy_from_slice(&sine(440.0, 0.1, 1200));
        let (l, _) = run(&mut c, &x, |b| {
            if b == 25 {
                p.set(on, 0.0);
            }
        });
        assert!(
            peak(&l[19200..28800]) > 1e-4,
            "missing first repeat for {on:?}"
        );
        if on != P::ReverbOn {
            assert!(peak(&l[33600..36000]) > 1e-4, "feedback cut in the gap");
        }
    }
}

#[test]
fn cabinet_changes_are_smooth_and_do_not_replay_old_audio() {
    let (a, b) = toggle_with("cabinet change", &|p| p.set(P::CabOn, 1.0), &|p, on| {
        p.set(P::CabIr, if on { 0.0 } else { 2.0 })
    });
    assert!(a < -55.0 && b < -55.0);
    let p = clean_params();
    p.set(P::CabOn, 1.0);
    let mut c = chain(&p);
    run(&mut c, &sine(220.0, 0.1, 12013), |_| {});
    p.set(P::CabIr, 0.0);
    run(&mut c, &vec![0.0; 48000], |_| {});
    p.set(P::CabIr, 2.0);
    let (l, _) = run(&mut c, &[0.0; 4096], |_| {});
    assert!(peak(&l) < 1e-6);
}

#[test]
fn replacing_a_live_ir_mid_fade_keeps_the_waveform_continuous() {
    use haze_dsp::chain::{Chain, Cmd};
    use haze_dsp::conv::IrSpectrum;
    use std::sync::Arc;

    let p = clean_params();
    p.set(P::CabOn, 1.0);
    p.set(P::CabIr, 3.0);
    let (mut c, mut handles) = Chain::new(FS, p, Arc::default(), None);
    let x = sine(196.0, 0.1, 48000);
    let (l, _) = run(&mut c, &x, |b| {
        if (100..105).contains(&b) {
            let mut ir = vec![0.0; if b % 2 == 0 { 1 } else { 257 }];
            *ir.last_mut().unwrap() = if b % 2 == 0 { 1.0 } else { -1.0 };
            handles
                .cmds
                .push(Cmd::SetIr(3, Box::new(IrSpectrum::new(&ir, "live"))))
                .ok()
                .unwrap();
        }
    });
    let burst = db(peak(&highpass(&l, 4000.0)[99 * BLOCK..110 * BLOCK]) / peak(&l));
    assert!(burst < -55.0, "live IR change {burst:.1} dB");
}

#[test]
fn limiter_holds_gain_between_guitar_peaks() {
    for fs in [44100, 48000, 96000] {
        let mut lim = haze_dsp::blocks::Limiter::new(fs as f32);
        for i in 0..fs {
            let x = 4.0 * (std::f32::consts::TAU * 82.0 * i as f32 / fs as f32).cos();
            let (l, r) = lim.tick(x, 0.5);
            assert!(l.abs() <= 0.966001);
            assert!((r - 0.5 * 0.966 / 4.0).abs() < 0.0001);
        }
        for _ in 0..fs {
            lim.tick(0.0, 0.0);
        }
        assert!(lim.tick(0.5, 0.0).0 > 0.499);
    }
}
