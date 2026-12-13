# PC engine sound audit (`haze-dsp`)

Measured on the PC engine at 48 kHz, 256-sample buffers. Every number below comes from
`crates/haze-dsp/tests/audit.rs`:

```bash
cargo test --release -p haze-dsp --test audit -- --ignored --nocapture audit
HAZE_BENCH=rig cargo test --release -p haze-dsp --test audit -- --ignored --nocapture cpu_bench
```

"Before" is commit `8a586d9` (before this work), "after" is this branch. The regressions that
keep the fixes in place are in `crates/haze-dsp/tests/quality.rs`.

## Ranked findings

Worst first: how much you hear it on a guitar, not how big the number is.

| # | Block | Problem | Before | After | Fix |
|---|-------|---------|--------|-------|-----|
| 1 | Amp (Crunch, Brown, Lead, Modern) | Aliasing of the 1x tanh preamp and power stage: inharmonic haze on high notes. Inharmonic energy, 3109 Hz sine, gain 1, master 1 | Brown −18.9 dB, Crunch −20.0 dB | Brown −57.5 dB, Crunch −62.9 dB | ADAA1 (antiderivative anti-aliasing, `ln cosh`) on both preamp stages, power stage 4x oversampled with ADAA inside |
| 2 | Drive (RAT, Metal Zone, Muff) | Hard clipping at 1x aliases. 3109 Hz | RAT −31.7, Metal Zone −31.3, Muff −30.6 dB | RAT −66.3, Metal Zone −66, Muff −45.2 dB | ADAA1 with each model's analytic antiderivative (Muff: two cascaded ADAA stages); 4x oversampler rebuilt from Butterworth to polyphase IIR half-bands (stage 1 −102 dB stopband) |
| 3 | Cab, Lo-fi, EQ, Chorus, Pitch unit | Hard cut when a block is switched: clicks. Burst after the switch, 4 kHz high-passed, dB re signal peak (on / off) | cab −27.2 / −7.4, lo-fi −19.1 / −4.5, eq −50.7 / −18.6, chorus −27.7 / −13.8, fx pitch −26.7 / −13.9 | cab −54.3 / −60.1, lo-fi −37.8 / −36.8 (its own steady noise −36.6), eq −79.9 / −75.6, chorus −68.3 / −68.3, fx pitch −71.4 / −68.4 | 10 ms crossfade (`Fade`) on every block switch; blocks keep being fed while off so they come back warm |
| 4 | Delay, Reverb | Switching off cut the tail dead (−26 / −27 dB click), no trails | delay off −26.3, reverb off −27.3 dB | −104.1, −103.4 dB | Trails: the input is faded, the block runs on until its output peak falls under 1e-5, then stops (exact zeros, no CPU) |
| 5 | Drive, Gate, Harmonizer, Comp | Same switch clicks, smaller | drive −23.5 / −20.3, gate on −24.8, harmonizer −27.6 / −29.9, comp off −49.0 | drive −67.7 / −69.1, gate −68.8, harmonizer −68.7 / −80.8, comp −82.3 / −79.6 | Same crossfade; FX unit no longer clears its delay line on a kind change |
| 6 | All knobs | Zipper noise: knob values stepped once per buffer (5.3 ms). Inharmonic energy of a 220 Hz sine during a 0.5 s sweep | amp bass −43.2, treble −44.8, drive level −39.4, amount −40.7, delay mix −46.0, direct −39.6, reverb mix −42.9, chorus depth −44.7, eq level −41.4, eq gain −48.5 dB | −63.0, −54.6 (held floor −70.7), −69.1, −73.4, −66.8, −62.6, −59.7, −70.5, −70.0, −69.5 dB | 20 ms one-pole smoothing per sample on 16 knobs in the chain; filter coefficients redesigned every 16 samples from the smoothed values; compressor makeup and wah pedal glide |
| 7 | Pitch shifter (FX unit, +7) | Fixed 45 ms grains crossfaded off-period: a comb / warble on held notes. Inharmonic energy off the shifted note | −25.5 dB at every pitch | note known: 110 Hz −73.1, 440 Hz −59.1, 659 Hz −53.7 dB; no note: −25.5 (unchanged) | Grain length locked to a whole number of the tuner's detected periods, smooth-phase window weights, position resync at the wrap |
| 8 | Delay (modulated types) | Linear interpolation of a moving read: top end swings with the LFO. 10 kHz amplitude modulation, MODULATE delay | 2.0 dB p-p | 0.55 dB | 4-point Hermite (Catmull-Rom) reads in `DelayLine`; pre-delay and reverb diffusers use integer taps |
| 9 | Reverb | Metallic ringing of the FDN modes. Share of tail energy in the strongest 1 % of bins (white noise 5.5 %) | room 12.3, spring 15.9, plate 9.7, hall 8.3, modulate 6.2 % | 8.9, 9.7, 8.3, 7.2, 5.9 % | Longer, co-prime FDN lines (1277 .. 3583), diffuser lengths scaled per type, more line modulation; damping retuned (`DAMP_K` 0.85) so the tail tilt stays within 1.5 dB of before |
| 10 | Whole chain | Denormals: a decaying tail into silence | +51 .. +58 % CPU per buffer | −1 .. +5 % | Flush-to-zero / denormals-are-zero (MXCSR on x86_64, FPCR.FZ on aarch64) for the duration of `Chain::process` |

### Checked, no problem found

| Block | Measure | Value |
|-------|---------|-------|
| DC offset | every drive / amp / effect, DC re RMS | ≤ −56 dB before and after |
| Compressor | THD at 82 Hz, default settings | −65.4 dB |
| Stereo | chorus L/R correlation 0.69, mono fold −0.9 dB; reverb L/R correlation ~0 | unchanged |
| Level on switching (DI riff, crunch rig) | chorus, tremolo, delay, reverb, flat EQ, drives | within ±1.2 dB |

## CPU

`cpu_bench`, best of 9 runs of 5 s, one core of the development machine (Ryzen, `--release`).

| Load | Before | After |
|------|--------|-------|
| Every block on | 4.6 % | 6.0 .. 6.3 % |
| Typical rig (drive, amp, cab, delay, reverb) | 2.13 .. 2.19 % | 2.93 .. 2.98 % |
| Amp, Brown | 0.91 % | 1.34 % |
| Amp, Clean | 0.57 % | 1.02 % |
| Drive | 0.32 % | 0.43 % |
| Reverb | 0.36 % | 0.43 % |
| Delay | 0.07 % | 0.10 % |
| Chorus | 0.05 % | 0.07 % |
| Silence after a tail, no FTZ / FTZ | +51 .. +58 % / −1 .. +5 % per buffer | |

Most of the extra cost is the amp's oversampled power stage. Blocks that are off and have
finished their tail no longer run at all, so a typical rig with half the blocks off costs less
than "every block on" by more than before. The README still quotes 4.8 % (the old
`realtime_factor` figure); the new figure for every block on is about 6 %.

## Follow-up measurements

Run `cargo test --release -p haze-dsp --test quality -- --nocapture` at 48 kHz.
The earlier audit above records the state before these changes.

| Case | Earlier | Current |
|------|---------|---------|
| Cabinet slots 2 → 0 → 2, 196 Hz sine, peak above 4 kHz relative to signal peak | −8.7 / −3.7 dB | −78.5 / −79.4 dB |
| Cabinet bypass on / off, same signal | −54.3 / −60.1 dB | −60.0 / −60.0 dB |
| Pitch +7 without tuner, off-target energy at 110 / 440 / 659 Hz | about −25.5 dB | −73.0 / −59.1 / −53.6 dB |

- All IRs use one input history. The forward FFT continues in bypass. Switching slots or replacing
  a live IR blends the two outputs over 15 ms, starting at the next convolution block.
- Both delays and reverb now survive a silent gap before the first echo or between repeats.
  After bypass, the blocks keep running for 4.1 s (delay) or 0.8 s (reverb) of continuous
  output below −100 dBFS to cover reverse reads and pre-delay.
- Without a detected note, the pitch shifter searches for similar waveform segments near the
  nominal head spacing. It keeps the last spacing if no close match exists. The measurements
  cover sustained single tones. Complex chords may still produce audible modulation.

## Remaining limitations

- **Compressor post-level** drops 7 dB on switching it on with the default makeup of 0. By design:
  the app computes auto makeup for patches (`katana-studio` `app.rs`).
- **Lo-fi** switch is at its own steady noise level (−37 dB); nothing left to fix there.

## Regression tests

`crates/haze-dsp/tests/quality.rs`, run with `cargo test --release -p haze-dsp`:

| Test | Guards |
|------|--------|
| `high_gain_amp_does_not_alias` | voicings 3..6 < −50 dB, clean pushed < −65 dB at 3109 Hz |
| `hard_clipping_drives_do_not_alias` | RAT, Metal Zone < −60 / −65 dB, Muff < −40 dB |
| `oversampler_is_flat_and_rejects_images` | ±0.1 dB to 18 kHz, half-band stopband < −90 dB |
| `switching_blocks_does_not_click` | drive, comp, chorus, delay, reverb, harmonizer, EQ, pitch unit < −55 dB on and off |
| `switching_level_neutral_blocks_keeps_the_level` | chorus, tremolo, comp, delay, reverb, flat EQ within ±1 dB |
| `knob_sweeps_do_not_zipper` | 7 knobs < −52 dB |
| `modulated_delay_reads_keep_the_top_end` | 10 kHz AM < 1 dB, fractional reads on the sine |
| `reverb_tails_do_not_ring` | top-1 % share per type (9 .. 12.5 %) |
| `pitch_shifter_locks_to_the_note` | +7 with or without a known note < −45 dB |
| `denormals_are_flushed_in_the_callback` | FTZ inside the guard, restored after |
| `delay_and_reverb_ring_on_after_switching_off_then_stop` | trails audible, exact silence afterwards |
| `full_chain_stays_finite_under_abuse` | every block on, extreme settings: finite, within ±1 |
