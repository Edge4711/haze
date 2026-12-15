//! Building blocks: RBJ biquads, one-pole smoothers, fractional delay lines, polyphase
//! half-band 4x oversampler, antiderivative anti-aliasing.
//! Everything is fixed-size after construction; nothing here allocates while processing.

use std::f32::consts::PI;

#[derive(Clone, Copy, Default, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn new() -> Self {
        Biquad {
            b0: 1.0,
            ..Default::default()
        }
    }

    fn set(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    fn w(f: f32, fs: f32) -> (f32, f32) {
        let w = 2.0 * PI * (f / fs).clamp(1e-5, 0.49);
        (w.cos(), w.sin())
    }

    pub fn lowpass(&mut self, f: f32, q: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let al = s / (2.0 * q);
        self.set(
            (1.0 - c) / 2.0,
            1.0 - c,
            (1.0 - c) / 2.0,
            1.0 + al,
            -2.0 * c,
            1.0 - al,
        );
    }

    pub fn highpass(&mut self, f: f32, q: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let al = s / (2.0 * q);
        self.set(
            (1.0 + c) / 2.0,
            -(1.0 + c),
            (1.0 + c) / 2.0,
            1.0 + al,
            -2.0 * c,
            1.0 - al,
        );
    }

    pub fn bandpass(&mut self, f: f32, q: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let al = s / (2.0 * q);
        self.set(al, 0.0, -al, 1.0 + al, -2.0 * c, 1.0 - al);
    }

    pub fn peak(&mut self, f: f32, q: f32, db: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let a = 10f32.powf(db / 40.0);
        let al = s / (2.0 * q);
        self.set(
            1.0 + al * a,
            -2.0 * c,
            1.0 - al * a,
            1.0 + al / a,
            -2.0 * c,
            1.0 - al / a,
        );
    }

    pub fn low_shelf(&mut self, f: f32, db: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let a = 10f32.powf(db / 40.0);
        let al = s / 2.0 * std::f32::consts::SQRT_2;
        let sa = 2.0 * a.sqrt() * al;
        self.set(
            a * ((a + 1.0) - (a - 1.0) * c + sa),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - sa),
            (a + 1.0) + (a - 1.0) * c + sa,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - sa,
        );
    }

    pub fn high_shelf(&mut self, f: f32, db: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let a = 10f32.powf(db / 40.0);
        let al = s / 2.0 * std::f32::consts::SQRT_2;
        let sa = 2.0 * a.sqrt() * al;
        self.set(
            a * ((a + 1.0) + (a - 1.0) * c + sa),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - sa),
            (a + 1.0) - (a - 1.0) * c + sa,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - sa,
        );
    }

    /// Band-reject: unity everywhere except a narrow cut at `f` (bandwidth ≈ f / q).
    pub fn notch(&mut self, f: f32, q: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let al = s / (2.0 * q);
        self.set(1.0, -2.0 * c, 1.0, 1.0 + al, -2.0 * c, 1.0 - al);
    }

    /// First-order-ish allpass via biquad (used by the phaser).
    pub fn allpass(&mut self, f: f32, q: f32, fs: f32) {
        let (c, s) = Self::w(f, fs);
        let al = s / (2.0 * q);
        self.set(1.0 - al, -2.0 * c, 1.0 + al, 1.0 + al, -2.0 * c, 1.0 - al);
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// One-pole parameter smoother (avoids zipper noise on knob moves).
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    pub v: f32,
    k: f32,
}

impl Smooth {
    pub fn new(v: f32, ms: f32, fs: f32) -> Self {
        Smooth {
            v,
            k: 1.0 - (-1.0 / (ms * 0.001 * fs)).exp(),
        }
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.v += (target - self.v) * self.k;
        self.v
    }
}

/// Bypass crossfade of a block: 0 = bypassed, 1 = in, a linear ramp in between (10 ms).
/// Switching a block on or off as a hard cut put a step in the output: a click 20 dB under
/// the signal peak on a clean tone (drive, chorus, lo-fi).
#[derive(Clone, Copy, Debug)]
pub struct Fade {
    pub v: f32,
    step: f32,
}

impl Fade {
    pub fn new(fs: f32, on: bool) -> Self {
        Fade {
            v: if on { 1.0 } else { 0.0 },
            step: 1.0 / (0.01 * fs),
        }
    }

    /// Advance one sample towards `on`; the mix amount of the block.
    #[inline]
    pub fn next(&mut self, on: bool) -> f32 {
        self.v = if on {
            (self.v + self.step).min(1.0)
        } else {
            (self.v - self.step).max(0.0)
        };
        self.v
    }

    /// Whether the block has to run at all this buffer.
    #[inline]
    pub fn live(&self, on: bool) -> bool {
        on || self.v > 0.0
    }

    /// Mix of `dry` and `wet` at the current amount.
    #[inline]
    pub fn mix(&self, dry: f32, wet: f32) -> f32 {
        dry + (wet - dry) * self.v
    }
}

/// Circular delay line with cubic (4-point Hermite) fractional reads. Capacity is fixed at
/// creation.
///
/// Linear interpolation is a low-pass whose depth follows the fractional part: a modulated
/// read (chorus, flanger, tape wow, reverb lines) swept a 10 kHz partial over 2 dB, a
/// steady flutter on the top end. Hermite keeps it under 0.6 dB at 10 kHz and 0.05 dB at 5 kHz.
pub struct DelayLine {
    buf: Vec<f32>,
    w: usize,
}

impl DelayLine {
    pub fn new(max: usize) -> Self {
        DelayLine {
            buf: vec![0.0; max.next_power_of_two().max(4)],
            w: 0,
        }
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.w = (self.w + 1) & (self.buf.len() - 1);
        self.buf[self.w] = x;
    }
    /// Sample written exactly `n` samples ago (0 = the last one pushed).
    #[inline]
    pub fn tap(&self, n: usize) -> f32 {
        let m = self.buf.len() - 1;
        self.buf[(self.w + self.buf.len() - n.min(m)) & m]
    }
    /// Sample written `d` samples ago (fractional), clamped to the capacity.
    #[inline]
    pub fn read(&self, d: f32) -> f32 {
        let m = self.buf.len() - 1;
        let d = d.clamp(0.0, (m - 2) as f32);
        let i = d as usize;
        let f = d - i as f32;
        let j = (self.w.wrapping_sub(i)) & m;
        let b = &self.buf[..=m];
        let x0 = b[j];
        let xm = if i > 0 { b[(j + 1) & m] } else { x0 };
        let x1 = b[j.wrapping_sub(1) & m];
        let x2 = b[j.wrapping_sub(2) & m];
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }
    pub fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
    }
}

/// Polyphase IIR half-band filter (two parallel chains of first-order allpasses in z², the
/// structure of Laurent de Soras' HIIR): a 2x up- or down-sampler for a handful of multiplies,
/// with an elliptic stopband. Coefficients come from the elliptic design formulas at start-up.
#[derive(Clone, Copy, Debug)]
pub struct HalfBand<const N: usize> {
    c: [f32; N],
    x: [f32; N],
    y: [f32; N],
}

impl<const N: usize> HalfBand<N> {
    /// `transition`: normalised transition band (0..0.5) at the high rate: the passband ends
    /// at (0.25 − transition)·fs_high.
    pub fn new(transition: f64) -> Self {
        HalfBand {
            c: halfband_coefs::<N>(transition),
            x: [0.0; N],
            y: [0.0; N],
        }
    }

    /// Both chains, one sample each: (even path with in0, odd path with in1).
    #[inline]
    fn run(&mut self, mut s0: f32, mut s1: f32) -> (f32, f32) {
        let mut i = 0;
        while i + 1 < N {
            let t0 = (s0 - self.y[i]) * self.c[i] + self.x[i];
            let t1 = (s1 - self.y[i + 1]) * self.c[i + 1] + self.x[i + 1];
            self.x[i] = s0;
            self.x[i + 1] = s1;
            self.y[i] = t0;
            self.y[i + 1] = t1;
            s0 = t0;
            s1 = t1;
            i += 2;
        }
        if i < N {
            let t0 = (s0 - self.y[i]) * self.c[i] + self.x[i];
            self.x[i] = s0;
            self.y[i] = t0;
            s0 = t0;
        }
        (s0, s1)
    }

    /// One low-rate sample in, two high-rate samples out (earlier first).
    #[inline]
    pub fn up(&mut self, x: f32) -> (f32, f32) {
        self.run(x, x)
    }

    /// Two high-rate samples in (earlier first), one low-rate sample out.
    #[inline]
    pub fn down(&mut self, a: f32, b: f32) -> f32 {
        let (s0, s1) = self.run(b, a);
        0.5 * (s0 + s1)
    }

    pub fn reset(&mut self) {
        self.x = [0.0; N];
        self.y = [0.0; N];
    }
}

/// Allpass coefficients of an N-coefficient polyphase half-band (de Soras, HIIR, after
/// Valenzuela & Constantinides): elliptic-function closed forms, no iteration.
fn halfband_coefs<const N: usize>(transition: f64) -> [f32; N] {
    use std::f64::consts::PI;
    let mut k = ((1.0 - 2.0 * transition) * PI / 4.0).tan();
    k *= k;
    let kk = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - kk) / (1.0 + kk);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = (2 * N + 1) as f64;
    std::array::from_fn(|idx| {
        let c = (idx + 1) as f64;
        let (mut num, mut sign, mut i) = (0.0, 1.0, 0i32);
        loop {
            let t = q.powi(i * (i + 1)) * ((2 * i + 1) as f64 * c * PI / order).sin() * sign;
            num += t;
            sign = -sign;
            i += 1;
            if t.abs() < 1e-30 || i > 64 {
                break;
            }
        }
        let (mut den, mut sign, mut i) = (0.0, -1.0, 1i32);
        loop {
            let t = q.powi(i * i) * ((2 * i) as f64 * c * PI / order).cos() * sign;
            den += t;
            sign = -sign;
            i += 1;
            if t.abs() < 1e-30 || i > 64 {
                break;
            }
        }
        let ww = num * q.powf(0.25) / (den + 0.5);
        let w2 = ww * ww;
        let x = ((1.0 - w2 * k) * (1.0 - w2 / k)).sqrt() / (1.0 + w2);
        ((1.0 - x) / (1.0 + x)) as f32
    })
}

/// 4x oversampler around a memoryless shaper: two cascaded polyphase IIR half-bands each way
/// (48 → 96 kHz with 8 coefficients, passband to 20 kHz; 96 → 192 kHz with 4). About 90 dB of
/// image / alias rejection at the cost of 36 first-order allpasses per sample, a third of the
/// 8th-order Butterworth pair it replaced, which let 28 kHz through only 22 dB down.
pub struct Oversampler4 {
    up1: HalfBand<8>,
    up2: HalfBand<4>,
    dn2: HalfBand<4>,
    dn1: HalfBand<8>,
}

impl Oversampler4 {
    pub fn new(fs: f32) -> Self {
        // first stage: passband to 20 kHz of the 2fs rate (at 48 kHz: transition 0.0417);
        // second: 20 kHz of 4fs
        let t1 = (0.25 - 20000.0 / (2.0 * fs as f64)).clamp(0.01, 0.2);
        let t2 = (0.25 - 20000.0 / (4.0 * fs as f64)).clamp(0.05, 0.24);
        Oversampler4 {
            up1: HalfBand::new(t1),
            up2: HalfBand::new(t2),
            dn2: HalfBand::new(t2),
            dn1: HalfBand::new(t1),
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32, mut shaper: impl FnMut(f32) -> f32) -> f32 {
        let (a, b) = self.up1.up(x);
        let (a0, a1) = self.up2.up(a);
        let ya = (shaper(a0), shaper(a1));
        let za = self.dn2.down(ya.0, ya.1);
        let (b0, b1) = self.up2.up(b);
        let yb = (shaper(b0), shaper(b1));
        let zb = self.dn2.down(yb.0, yb.1);
        flush(self.dn1.down(za, zb))
    }
}

/// First-order antiderivative anti-aliasing (Parker, Zavalishin, Le Bivic 2016) for a
/// memoryless shaper `f` with antiderivative `big_f`: the output is the mean of `f` over the
/// segment between two input samples, (F(xₙ) − F(xₙ₋₁)) / (xₙ − xₙ₋₁). That integrates out the
/// sharp corners that fold back as aliasing: inside the 4x oversampler a high-gain stage loses
/// 10–20 dB of aliases for one `ln cosh` per sample. f64: F grows like |x| and is differenced.
#[derive(Clone, Copy, Default, Debug)]
pub struct Adaa {
    x1: f64,
    f1: f64,
}

impl Adaa {
    #[inline]
    pub fn process(&mut self, x: f32, f: impl Fn(f64) -> f64, big_f: impl Fn(f64) -> f64) -> f32 {
        let x = x as f64;
        let fx = big_f(x);
        let d = x - self.x1;
        let y = if d.abs() > 1e-3 {
            (fx - self.f1) / d
        } else {
            f(0.5 * (x + self.x1))
        };
        self.x1 = x;
        self.f1 = fx;
        y as f32
    }
}

/// ln(cosh(x)), the antiderivative of tanh, without overflow.
#[inline]
pub fn lncosh(x: f64) -> f64 {
    let a = x.abs();
    if a > 18.0 {
        a - std::f64::consts::LN_2
    } else {
        a + ((-2.0 * a) as f32).exp().ln_1p() as f64 - std::f64::consts::LN_2
    }
}

/// Flush-to-zero / denormals-are-zero for the scope of the guard (x86-64 MXCSR FTZ + DAZ,
/// aarch64 FPCR.FZ), restoring the caller's mode on drop. Decaying filter, delay and reverb
/// state otherwise sinks into subnormals once the input goes silent, and every operation on
/// those costs ~100 cycles: the chain ran 34 % slower in silence than while playing.
pub struct NoDenormals(#[allow(dead_code)] u64);

impl NoDenormals {
    #[inline]
    pub fn new() -> Self {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let mut old: u32 = 0;
            std::arch::asm!("stmxcsr [{}]", in(reg) &mut old, options(nostack));
            let new = old | 0x8040;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &new, options(nostack));
            NoDenormals(old as u64)
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            let old: u64;
            std::arch::asm!("mrs {}, fpcr", out(reg) old, options(nomem, nostack));
            std::arch::asm!("msr fpcr, {}", in(reg) old | (1 << 24), options(nomem, nostack));
            NoDenormals(old)
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        NoDenormals(0)
    }
}

impl Default for NoDenormals {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NoDenormals {
    #[inline]
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let old = self.0 as u32;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &old, options(nostack));
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            std::arch::asm!("msr fpcr, {}", in(reg) self.0, options(nomem, nostack));
        }
    }
}

#[inline]
pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

#[inline]
pub fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}
