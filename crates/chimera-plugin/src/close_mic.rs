//! The website's close-mic chain (a low shelf, a presence peak, a fast compressor, make-up gain),
//! which there is Web Audio nodes, in Rust for the audio thread. Close to the browser's, not identical:
//! its `DynamicsCompressorNode` has its own knee curve and pre-delay. Allocation-free, per sample.
//!
//! Without that pre-delay the compressor reacts after a hit's first peak, and the make-up gain took
//! peaks to +5 dBFS (a host's bounce at 0 dB Gain clipped). So the chain ends in a peak limiter. Below its
//! ceiling it does nothing, except for the 50 ms or so after a peak it turned down, while it lets go.

use chimera::math::{cos, exp, ln, pow, sin, sqrt};

const TWO_PI: f64 = core::f64::consts::TAU;

const SHELF_HZ: f64 = 120.0;
const SHELF_DB: f64 = 9.0;
const PEAK_HZ: f64 = 3500.0;
const PEAK_Q: f64 = 0.8;
const PEAK_DB: f64 = 3.0;
const THRESHOLD_DB: f64 = -28.0;
const KNEE_DB: f64 = 8.0;
const RATIO: f64 = 5.0;
const ATTACK: f64 = 0.002;
const RELEASE: f64 = 0.12;
/// The website's make-up gain (2.2) and what `DynamicsCompressorNode` adds by itself for these settings
/// (about 12 dB): how much a full-scale peak is turned down, to the power 0.6.
const MAKEUP: f64 = 2.2 * 4.07;
/// The limiter's ceiling: -1 dBFS.
const CEILING: f64 = 0.891;
/// How fast the limiter lets go after a peak (s).
const LIMIT_RELEASE: f64 = 0.05;

/// A biquad in transposed direct form II.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn normalised(b: [f64; 3], a: [f64; 3]) -> Biquad {
        Biquad { b0: b[0] / a[0], b1: b[1] / a[0], b2: b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0], z1: 0.0, z2: 0.0 }
    }

    /// As Web Audio's `lowshelf` (shelf slope 1).
    fn low_shelf(fs: f64, hz: f64, db: f64) -> Biquad {
        let a = pow(10.0, db / 40.0);
        let w = TWO_PI * hz / fs;
        let (c, alpha) = (cos(w), sin(w) / 2.0 * sqrt(2.0));
        let k = 2.0 * sqrt(a) * alpha;
        Biquad::normalised(
            [a * ((a + 1.0) - (a - 1.0) * c + k), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - k)],
            [(a + 1.0) + (a - 1.0) * c + k, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - k],
        )
    }

    /// As Web Audio's `peaking`.
    fn peaking(fs: f64, hz: f64, q: f64, db: f64) -> Biquad {
        let a = pow(10.0, db / 40.0);
        let w = TWO_PI * hz / fs;
        let (c, alpha) = (cos(w), sin(w) / (2.0 * q));
        Biquad::normalised([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// How far to turn a level down (dB, at most 0), with a soft knee.
#[inline]
fn reduction_db(level_db: f64) -> f64 {
    let over = level_db - THRESHOLD_DB;
    let slope = 1.0 / RATIO - 1.0;
    if 2.0 * over <= -KNEE_DB {
        0.0
    } else if 2.0 * over >= KNEE_DB {
        slope * over
    } else {
        slope * (over + KNEE_DB / 2.0) * (over + KNEE_DB / 2.0) / (2.0 * KNEE_DB)
    }
}

#[derive(Clone, Debug)]
pub struct CloseMic {
    shelf: Biquad,
    peak: Biquad,
    attack: f64,
    release: f64,
    /// the reduction now (dB, at most 0)
    reduction: f64,
    limit_release: f64,
    /// the limiter's gain now (at most 1)
    limit: f64,
}

/// Below this a level counts as silence (dB).
const FLOOR_DB: f64 = -120.0;
const DB_PER_NEPER: f64 = 8.685889638065037;

impl CloseMic {
    pub fn new(fs: f64) -> CloseMic {
        CloseMic {
            shelf: Biquad::low_shelf(fs, SHELF_HZ, SHELF_DB),
            peak: Biquad::peaking(fs, PEAK_HZ, PEAK_Q, PEAK_DB),
            attack: exp(-1.0 / (ATTACK * fs)),
            release: exp(-1.0 / (RELEASE * fs)),
            reduction: 0.0,
            limit_release: exp(-1.0 / (LIMIT_RELEASE * fs)),
            limit: 1.0,
        }
    }

    pub fn process(&mut self, out: &mut [f32]) {
        for s in out.iter_mut() {
            let x = self.peak.process(self.shelf.process(*s as f64));
            let level = x.abs();
            let level_db = if level > 1e-6 { DB_PER_NEPER * ln(level) } else { FLOOR_DB };
            let want = reduction_db(level_db);
            // turning down is the attack, coming back up the release
            let k = if want < self.reduction { self.attack } else { self.release };
            self.reduction = want + k * (self.reduction - want);
            let y = x * pow(10.0, self.reduction / 20.0) * MAKEUP;
            // a peak over the ceiling is turned down at once, then the gain comes back up
            self.limit = 1.0 - self.limit_release * (1.0 - self.limit);
            if y.abs() * self.limit > CEILING {
                self.limit = CEILING / y.abs();
            }
            *s = (y * self.limit) as f32;
        }
    }
}

/// 100% mono-compatible mid/side head-baffle stereo widener (`L = M + w·S`, `R = M − w·S`, so
/// `(L + R) / 2 == M` identically). Preallocates a 4096-sample ring buffer and two Schroeder
/// allpass stages; zero heap allocations during rendering.
#[derive(Clone, Debug)]
pub struct StereoBaffle {
    ring: Vec<f64>,
    pos: usize,
    tap_a: usize,
    tap_b: usize,
    ap1_buf: Vec<f64>,
    ap1_pos: usize,
    ap2_buf: Vec<f64>,
    ap2_pos: usize,
    hp_x: f64,
    hp_y: f64,
    hp_c: f64,
    lp_y: f64,
    lp_c: f64,
}

impl Default for StereoBaffle {
    fn default() -> Self {
        Self::new(48000.0)
    }
}

impl StereoBaffle {
    pub fn new(fs: f64) -> Self {
        let fs = fs.max(8000.0);
        let len = 4096usize;
        let tap_a = ((0.0117 * fs).round() as usize).clamp(1, len - 2);
        let tap_b = ((0.0173 * fs).round() as usize).clamp(1, len - 2);
        let ap1_len = ((0.0023 * fs).round() as usize).clamp(4, 1024);
        let ap2_len = ((0.0037 * fs).round() as usize).clamp(4, 1024);
        StereoBaffle {
            ring: vec![0.0; len],
            pos: 0,
            tap_a,
            tap_b,
            ap1_buf: vec![0.0; ap1_len],
            ap1_pos: 0,
            ap2_buf: vec![0.0; ap2_len],
            ap2_pos: 0,
            hp_x: 0.0,
            hp_y: 0.0,
            hp_c: exp(-TWO_PI * 180.0 / fs),
            lp_y: 0.0,
            lp_c: 1.0 - exp(-TWO_PI * 5200.0 / fs),
        }
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ap1_buf.fill(0.0);
        self.ap2_buf.fill(0.0);
        self.hp_x = 0.0;
        self.hp_y = 0.0;
        self.lp_y = 0.0;
    }

    #[inline]
    fn allpass(buf: &mut [f64], pos: &mut usize, x: f64, g: f64) -> f64 {
        let d = buf[*pos];
        let v = x - g * d;
        buf[*pos] = v;
        *pos += 1;
        if *pos >= buf.len() {
            *pos = 0;
        }
        d + g * v
    }

    /// Write `mono` into `left` and `right` with mid/side head-baffle width `width` (`0..1`).
    pub fn process_stereo(&mut self, mono: &[f32], left: &mut [f32], right: &mut [f32], width: f32) {
        let w = (width as f64).clamp(0.0, 1.0);
        if w <= 1e-5 {
            left.copy_from_slice(mono);
            right.copy_from_slice(mono);
            return;
        }
        let mask = self.ring.len() - 1;
        let gain = 0.58 * w;
        for i in 0..mono.len() {
            let m = mono[i] as f64;
            self.ring[self.pos] = m;
            let a = self.ring[(self.pos + self.ring.len() - self.tap_a) & mask];
            let b = self.ring[(self.pos + self.ring.len() - self.tap_b) & mask];
            self.pos = (self.pos + 1) & mask;

            let raw = 0.62 * a - 0.54 * b;
            // Highpass at 180 Hz so sub-bass stays 100% mono-centered
            let hp = self.hp_c * (self.hp_y + raw - self.hp_x);
            self.hp_x = raw;
            self.hp_y = hp;
            // Pinna air damping above 5.2 kHz
            self.lp_y += self.lp_c * (hp - self.lp_y);
            let s1 = Self::allpass(&mut self.ap1_buf, &mut self.ap1_pos, self.lp_y, 0.58);
            let side = Self::allpass(&mut self.ap2_buf, &mut self.ap2_pos, s1, -0.53) * gain;
            left[i] = (m + side) as f32;
            right[i] = (m - side) as f32;
        }
    }

    /// Widen an existing stereo pair (`left`, `right`) in place while preserving exact mono sum `(L + R) / 2`.
    pub fn process_stereo_in_place(&mut self, left: &mut [f32], right: &mut [f32], width: f32) {
        let w = (width as f64).clamp(0.0, 1.0);
        if w <= 1e-5 {
            return;
        }
        let mask = self.ring.len() - 1;
        let gain = 0.45 * w;
        let n = left.len().min(right.len());
        for i in 0..n {
            let l = left[i] as f64;
            let r = right[i] as f64;
            let m = 0.5 * (l + r);
            let s_in = 0.5 * (l - r) * (1.0 + 0.35 * w);
            self.ring[self.pos] = m;
            let a = self.ring[(self.pos + self.ring.len() - self.tap_a) & mask];
            let b = self.ring[(self.pos + self.ring.len() - self.tap_b) & mask];
            self.pos = (self.pos + 1) & mask;
            let raw = 0.62 * a - 0.54 * b;
            let hp = self.hp_c * (self.hp_y + raw - self.hp_x);
            self.hp_x = raw;
            self.hp_y = hp;
            self.lp_y += self.lp_c * (hp - self.lp_y);
            let s1 = Self::allpass(&mut self.ap1_buf, &mut self.ap1_pos, self.lp_y, 0.58);
            let side = s_in + Self::allpass(&mut self.ap2_buf, &mut self.ap2_pos, s1, -0.53) * gain;
            left[i] = (m + side) as f32;
            right[i] = (m - side) as f32;
        }
    }
}
