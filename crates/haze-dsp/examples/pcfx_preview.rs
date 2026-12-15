//! Render a clean reference followed by the six PC FX cards in UI order.
//! cargo run -p haze-dsp --example pcfx_preview -- preview.wav
use haze_dsp::{chain::write_wav, Chain, Meters, Params, Tuner, P};
use std::sync::Arc;

fn main() {
    const FS: usize = 48000;
    const BLOCK: usize = 160;
    let path = std::env::args_os()
        .nth(1)
        .expect("supply an output WAV path");
    let mut audio = Vec::new();
    for effect in [
        None,
        Some(P::PcHarmOn),
        Some(P::PcRhyOn),
        Some(P::PcShimOn),
        Some(P::PcFrzOn),
        Some(P::PcLofiOn),
        Some(P::PcStopOn),
    ] {
        let p = Arc::new(Params::default());
        p.set(P::Source, 1.0);
        p.set(P::Bpm, 100.0);
        let (tx, mut rx) = rtrb::RingBuffer::new(BLOCK);
        let mut tuner = Tuner::new(FS as f32);
        let (mut chain, _handles) =
            Chain::new(FS as f32, p.clone(), Arc::new(Meters::default()), Some(tx));
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        for start in (0..FS * 24 / 5).step_by(BLOCK) {
            if let Some(key) = effect {
                let on = match key {
                    P::PcFrzOn => start >= FS * 2,
                    P::PcStopOn => (FS * 3..FS * 4 + FS / 5).contains(&start),
                    _ => true,
                };
                p.set(key, on as i32 as f32);
            }
            chain.process(&[0.0; BLOCK], &mut l, &mut r);
            while let Ok(x) = rx.pop() {
                tuner.push(x);
            }
            if (start + BLOCK) % (FS / 15) == 0 {
                p.set(
                    P::PitchMidi,
                    tuner.estimate().map_or(-1.0, |note| note.midi_f),
                );
            }
            for i in 0..BLOCK {
                let remaining = FS * 24 / 5 - (start + i + 1);
                let fade = (remaining as f32 / (FS as f32 * 0.08)).min(1.0);
                audio.extend([l[i] * fade, r[i] * fade]);
            }
        }
        audio.resize(audio.len() + 2 * FS / 5, 0.0);
    }
    write_wav(std::path::Path::new(&path), FS as u32, &audio).unwrap();
}
