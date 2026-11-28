//! Self-oscillating two-mass vocal-fold model:
//!  - Ishizaka & Flanagan (1972): coupled lower/upper masses (m1, m2), nonlinear tissue springs,
//!    and 3× collision stiffness with increased contact damping during closure.
//!  - Pelorson, Hirschberg et al. (1994): smooth mobile boundary-layer flow separation along
//!    divergent fold margins (eliminating discontinuous Bernoulli switching buzz and 1/a² blowups).
//!  - Story & Titze (1995): body-cover mucosal thickness/coupling adjustments with vocal tension
//!    and high-register thinning.
//!  - Cycle-period PI tension servo on Q so self-oscillation locks onto MIDI target pitch in a DAW
//!    while preserving true aerodynamic voice onset, tract loading, and register transitions.

use crate::airway::network::{is_denormal, tiny};
use crate::math::{Drift, Rng, TAU, clamp, exp, js_max, js_min, pow, sin, smoothstep, sqrt};
use crate::physics::CM_H2O;
use crate::sources::glottis::GlottisParams;

const SUBSTEPS: usize = 4;
/// Base reference eigenfrequency (Hz) of the uncoupled adult-male Q=1 two-mass system under load.
const F0_REF: f64 = 132.0;
/// Closed-margin threshold (cm²) for intraglottal pressure switching.
const A_CLOSED: f64 = 2e-4;

#[derive(Clone, Debug)]
pub struct TwoMassGlottis {
    pub fs: f64,
    dt_sub: f64,
    pub params: GlottisParams,
    /// Membranous fold length scale (1.0 = adult male, 0.67 = female, 0.35 = child).
    pub fold_length: f64,
    /// Overall larynx/body scale (1.0 = adult male).
    pub body_scale: f64,

    // Mechanical state (cm, cm/s) relative to pre-phonatory rest position x0
    x1: f64,
    v1: f64,
    x2: f64,
    v2: f64,
    x1_r: f64,
    v1_r: f64,
    x2_r: f64,
    v2_r: f64,

    // Pitch-tracking tension servo & cycle detection
    q_int: f64,
    q_trim: f64,
    samples_since_cross: u32,
    last_period_samples: f64,
    phase_est: f64,
    cycle_index: u64,
    cycle_amp: f64,
    cycle_period_scale: f64,
    chaos_x: f64,

    // Slow pitch modulation (shared style with ParametricGlottis)
    vib_phase: f64,
    rng: Rng,
    drift: Drift,
    drift_value: f64,
    drift_counter: i32,
    pitch_factor: f64,

    // Smoothed control/telemetry states
    static_sm: f64,
    closure_sm: f64,
    effort_sm: f64,
    sm_coef: f64,
    dp_sm: f64,
    dp_coef: f64,
    voice_sm: f64,
    voice_coef: f64,

    pub area: f64,
    pub f0_now: f64,
    pub voicing: f64,
}

impl TwoMassGlottis {
    pub fn new(fs: f64, fold_length: f64, body_scale: f64) -> Self {
        TwoMassGlottis {
            fs,
            dt_sub: 1.0 / (fs * SUBSTEPS as f64),
            params: crate::sources::glottis::DEFAULT_GLOTTIS,
            fold_length,
            body_scale,
            x1: 0.0,
            v1: 0.0,
            x2: 0.0,
            v2: 0.0,
            x1_r: 0.0,
            v1_r: 0.0,
            x2_r: 0.0,
            v2_r: 0.0,
            q_int: 0.0,
            q_trim: 1.0,
            samples_since_cross: 0,
            last_period_samples: fs / 110.0,
            phase_est: 0.0,
            cycle_index: 0,
            cycle_amp: 1.0,
            cycle_period_scale: 1.0,
            chaos_x: 0.37,
            vib_phase: 0.0,
            rng: Rng::new(1972),
            drift: Drift::new(fs / 32.0, 0.3, 1995),
            drift_value: 0.0,
            drift_counter: 0,
            pitch_factor: 1.0,
            static_sm: 0.0,
            closure_sm: 0.0,
            effort_sm: 0.5,
            sm_coef: 1.0 - exp(-1.0 / (0.004 * fs)),
            dp_sm: 0.0,
            dp_coef: 1.0 - exp(-TAU * 35.0 / fs),
            voice_sm: 0.0,
            voice_coef: 1.0 - exp(-TAU * 28.0 / fs),
            area: 0.0,
            f0_now: 110.0,
            voicing: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.v1 = 0.0;
        self.x2 = 0.0;
        self.v2 = 0.0;
        self.x1_r = 0.0;
        self.v1_r = 0.0;
        self.x2_r = 0.0;
        self.v2_r = 0.0;
        self.q_int = 0.0;
        self.q_trim = 1.0;
        self.samples_since_cross = 0;
        self.phase_est = 0.0;
        self.dp_sm = 0.0;
        self.voice_sm = 0.0;
    }

    /// Reseed biological perturbation and drift for multi-throat ensembles.
    pub fn reseed(&mut self, seed: u32) {
        self.rng = Rng::new(seed ^ 1972);
        self.drift = Drift::new(self.fs / 32.0, 0.3, seed.wrapping_mul(0x85eb_ca6b) ^ 1995);
        self.vib_phase = (((seed >> 8) & 0xff) as f64) / 256.0;
    }

    /// Advance one internal sample given subglottal (`p_sub`) and supraglottal (`p_supra`)
    /// pressures (dyn/cm²). Returns effective glottal port area (cm²).
    #[inline]
    pub fn next(&mut self, p_sub: f64, p_supra: f64) -> f64 {
        let p = self.params;
        let dp = if p.ingressive { p_supra - p_sub } else { p_sub - p_supra };
        self.dp_sm += self.dp_coef * (dp - self.dp_sm);

        // Decimated vibrato & 1/f drift
        self.drift_counter -= 1;
        if self.drift_counter <= 0 {
            self.drift_counter = 32;
            self.drift_value = self.drift.step();
            self.vib_phase += ((p.vibrato_rate * 32.0) / self.fs) * (1.0 + 0.04 * self.drift_value);
            if self.vib_phase > 1.0 {
                self.vib_phase -= 1.0;
            }
            let cents = p.vibrato_depth * sin(TAU * self.vib_phase) + p.drift * self.drift_value;
            self.pitch_factor = pow(2.0, cents / 1200.0);
        }

        let mut f0_goal = clamp(p.f0 * self.pitch_factor, 35.0, 1400.0);
        if p.fry > 0.0 {
            f0_goal = f0_goal * (1.0 - p.fry) + js_min(f0_goal, 52.0) * p.fry;
        }
        let f0_inst = f0_goal / self.cycle_period_scale;
        self.f0_now = f0_goal;

        let sc = self.sm_coef;
        self.closure_sm += sc * (p.closure - self.closure_sm);
        self.static_sm += sc * (p.abduction + p.chink - self.static_sm);
        self.effort_sm += sc * (p.effort - self.effort_sm);

        let k_body = clamp(self.body_scale, 0.5, 1.3);
        let lg = 1.4 * clamp(self.fold_length, 0.25, 1.3);
        let mass_scale = js_max(0.12, self.fold_length * k_body * k_body);

        // Whisper mode (amplitude == 0) suppresses fold oscillation while keeping static glottal gap
        let whisper = p.amplitude <= 1e-6;
        let abduct_only = js_max(0.0, self.static_sm - p.chink);

        // Pre-phonatory rest half-width x0 (cm): widens with abduction/breathiness, narrows with
        // pressed adduction, and compresses negative under forced glottal closure (glottal stop).
        let pressed = clamp(1.0 - (p.open_quotient - 0.42) / 0.45, 0.0, 1.0);
        let x0_phon = (0.016 - 0.013 * pressed + 0.008 * (1.0 - self.effort_sm)) * k_body;
        let x0_abduct = abduct_only / js_max(0.4, 2.0 * lg);
        let x0_close = -0.06 * k_body * self.closure_sm;
        let x01 = x0_phon + x0_abduct + x0_close;
        // Slightly convergent rest profile helps reliable phonation onset (Titze 1988)
        let x02 = x01 * 0.88 - 0.002 * pressed * k_body;

        // Story & Titze (1995) body-cover thickness adaptation: high register / lax voice thins
        // the vibrating lower margin (falsetto/head transition)
        let high_reg = smoothstep(280.0, 620.0, f0_goal) * (1.0 - 0.55 * pressed);
        let d1 = 0.25 * k_body * (1.0 - 0.48 * high_reg);
        let d2 = 0.05 * k_body * (1.0 - 0.20 * high_reg);

        // Tension factor Q (Ishizaka & Flanagan 1972) + cycle-period servo trim
        let q = clamp((f0_inst / F0_REF) * self.q_trim, 0.22, 11.5);
        let m1 = (0.125 * mass_scale) / q;
        let m2 = (0.025 * mass_scale) / q;
        let k1 = 80_000.0 * mass_scale * q;
        let k2 = 8_000.0 * mass_scale * q;
        // Cover wave coupling stiffens slightly with closure_sharpness / brightness
        let kc = 25_000.0 * mass_scale * q * (0.75 + 0.5 * p.closure_sharpness);

        // Base tissue damping ratios (Ishizaka & Flanagan: ζ₁ = 0.1, ζ₂ = 0.6; higher in whisper/fry)
        let extra_damp = if whisper { 2.2 } else { 0.0 } + 0.25 * p.fry;
        let z1_open = 0.12 + extra_damp;
        let z2_open = 0.58 + extra_damp;
        let c1_unit = 2.0 * sqrt(m1 * k1);
        let c2_unit = 2.0 * sqrt(m2 * k2);

        // Micro-asymmetry kick so folds start oscillating promptly once transglottal pressure
        // exceeds phonation threshold (~2 cmH2O) and glottis isn't abducted or clamped shut
        if !whisper && self.dp_sm > 1.8 * CM_H2O && abduct_only < 0.22 * k_body * k_body && self.closure_sm < 0.5 {
            if self.x1.abs() < 1e-5 && self.v1.abs() < 1e-3 {
                self.v1 = 0.4;
                self.v2 = -0.2;
            }
        }

        let x1_before = self.x1;
        let dt = self.dt_sub;
        let dp_drive = if whisper { 0.0 } else { clamp(dp, -15.0 * CM_H2O, 35.0 * CM_H2O) };
        let p_sup = if p.ingressive {
            clamp(p_sub, -15.0 * CM_H2O, 25.0 * CM_H2O)
        } else {
            clamp(p_supra, -15.0 * CM_H2O, 25.0 * CM_H2O)
        };
        let p_sb = p_sup + dp_drive;
        let asym = clamp(p.asymmetry, 0.0, 1.0);
        let asym_on = asym > 1e-6;
        let alpha = clamp(1.0 - 0.52 * asym, 0.42, 1.0);
        let (m1_r, m2_r, k1_r, k2_r, kc_r) = (m1 / alpha, m2 / alpha, k1 * alpha, k2 * alpha, kc * alpha);
        let (c1_unit_r, c2_unit_r) = (2.0 * sqrt(m1_r * k1_r), 2.0 * sqrt(m2_r * k2_r));
        if !asym_on {
            self.x1_r = self.x1;
            self.v1_r = self.v1;
            self.x2_r = self.x2;
            self.v2_r = self.v2;
        }

        for _ in 0..SUBSTEPS {
            let g1 = x01 + self.x1;
            let g2 = x02 + self.x2;
            let (a1, a2) = if asym_on {
                let g1_r = x01 + self.x1_r;
                let g2_r = x02 + self.x2_r;
                (
                    lg * (js_max(0.0, g1) + js_max(0.0, g1_r)),
                    lg * (js_max(0.0, g2) + js_max(0.0, g2_r)),
                )
            } else {
                (2.0 * lg * js_max(0.0, g1), 2.0 * lg * js_max(0.0, g2))
            };

            // Pelorson et al. (1994) smooth mobile flow separation on rounded vocal-fold margins
            // (for ingressive inhalation, `a2` is upstream entrance and `a1` is tracheal exit).
            let (a_up, a_dn) = if p.ingressive { (a2, a1) } else { (a1, a2) };
            let (p_up, p_dn) = if whisper || dp_drive <= 0.0 {
                (0.0, 0.0)
            } else if a_up > A_CLOSED && a_dn > A_CLOSED {
                let ratio = a_dn / a_up;
                let attach = 1.0 - smoothstep(1.0, 1.32, ratio);
                let a_sep = if ratio <= 1.0 { a_dn } else { a_up + (a_dn - a_up) * attach * 0.55 };
                let bern1 = clamp((a_sep / a_up) * (a_sep / a_up), 0.0, 1.28);
                let p_m1 = p_sup + dp_drive * (1.0 - bern1);
                let p_m2 = if ratio <= 1.05 {
                    p_sup + 0.14 * dp_drive * js_max(0.0, 1.0 - bern1)
                } else {
                    p_sup
                };
                (p_m1, p_m2)
            } else if a_up > A_CLOSED && a_dn <= A_CLOSED {
                (p_sb, 0.5 * (p_sb + p_sup))
            } else {
                (0.45 * (p_sb + p_sup), p_sup)
            };
            let (p1, p2) = if p.ingressive { (p_dn, p_up) } else { (p_up, p_dn) };

            // Nonlinear tissue restoring + collision springs (η = 100 cm⁻², h_col = 3k, η_col = 500 cm⁻²)
            let mut f_elas1 = -k1 * self.x1 * (1.0 + 100.0 * self.x1 * self.x1);
            let mut z1 = z1_open;
            if g1 < 0.0 {
                f_elas1 -= 3.0 * k1 * g1 * (1.0 + 500.0 * g1 * g1);
                z1 += 1.0;
            }
            let mut f_elas2 = -k2 * self.x2 * (1.0 + 100.0 * self.x2 * self.x2);
            let mut z2 = z2_open;
            if g2 < 0.0 {
                f_elas2 -= 3.0 * k2 * g2 * (1.0 + 500.0 * g2 * g2);
                z2 += 1.0;
            }

            let f_cpl = kc * (self.x2 - self.x1);
            let f_aero1 = p1 * lg * d1;
            let f_aero2 = p2 * lg * d2;

            let acc1 = (f_aero1 + f_elas1 + f_cpl - z1 * c1_unit * self.v1) / m1;
            let acc2 = (f_aero2 + f_elas2 - f_cpl - z2 * c2_unit * self.v2) / m2;

            self.v1 += acc1 * dt;
            self.v2 += acc2 * dt;
            self.x1 = clamp(self.x1 + self.v1 * dt, -0.25 * k_body, 0.35 * k_body);
            self.x2 = clamp(self.x2 + self.v2 * dt, -0.25 * k_body, 0.35 * k_body);

            if asym_on {
                let g1_r = x01 + self.x1_r;
                let g2_r = x02 + self.x2_r;
                let mut f_elas1_r = -k1_r * self.x1_r * (1.0 + 100.0 * self.x1_r * self.x1_r);
                let mut z1_r = z1_open;
                if g1_r < 0.0 {
                    f_elas1_r -= 3.0 * k1_r * g1_r * (1.0 + 500.0 * g1_r * g1_r);
                    z1_r += 1.0;
                }
                let mut f_elas2_r = -k2_r * self.x2_r * (1.0 + 100.0 * self.x2_r * self.x2_r);
                let mut z2_r = z2_open;
                if g2_r < 0.0 {
                    f_elas2_r -= 3.0 * k2_r * g2_r * (1.0 + 500.0 * g2_r * g2_r);
                    z2_r += 1.0;
                }
                let f_cpl_r = kc_r * (self.x2_r - self.x1_r);
                let acc1_r = (f_aero1 + f_elas1_r + f_cpl_r - z1_r * c1_unit_r * self.v1_r) / m1_r;
                let acc2_r = (f_aero2 + f_elas2_r - f_cpl_r - z2_r * c2_unit_r * self.v2_r) / m2_r;
                self.v1_r += acc1_r * dt;
                self.v2_r += acc2_r * dt;
                self.x1_r = clamp(self.x1_r + self.v1_r * dt, -0.25 * k_body, 0.35 * k_body);
                self.x2_r = clamp(self.x2_r + self.v2_r * dt, -0.25 * k_body, 0.35 * k_body);
            }
        }

        if !self.x1.is_finite() || !self.x2.is_finite() || !self.v1.is_finite() || !self.v2.is_finite()
            || !self.x1_r.is_finite() || !self.x2_r.is_finite() || !self.v1_r.is_finite() || !self.v2_r.is_finite()
        {
            self.reset();
        }

        // Cycle boundary detection on upward zero-crossing of x1 → updates PI pitch trim + cycle perturbations
        self.samples_since_cross = self.samples_since_cross.saturating_add(1);
        let min_period = js_max(12.0, 0.52 * self.fs / f0_goal) as u32;
        let max_period = (2.2 * self.fs / f0_goal) as u32;
        if x1_before <= 0.0 && self.x1 > 0.0 && self.samples_since_cross >= min_period {
            let n_samp = self.samples_since_cross as f64;
            if self.samples_since_cross <= max_period && !whisper {
                let f_meas = self.fs / n_samp;
                let rel_err = clamp((f0_inst - f_meas) / f0_inst, -0.25, 0.25);
                self.q_int = clamp(self.q_int + 0.16 * rel_err, -0.32, 0.48);
                self.q_trim = clamp(1.0 + self.q_int + 0.10 * rel_err, 0.68, 1.48);
                self.last_period_samples = n_samp;
            }
            self.samples_since_cross = 0;
            self.phase_est = 0.0;
            self.cycle_index += 1;

            // Per-cycle jitter, shimmer, diplophonia, fry subharmonics, and chaos
            let alt = if self.cycle_index & 1 == 1 { 1.0 } else { -1.0 };
            let mut chaos_p = 0.0;
            let mut chaos_a = 0.0;
            if p.chaos > 0.0 {
                let r = 2.9 + 1.1 * js_min(1.0, p.chaos);
                self.chaos_x = r * self.chaos_x * (1.0 - self.chaos_x);
                if !(self.chaos_x > 0.0 && self.chaos_x < 1.0) {
                    self.chaos_x = 0.37;
                }
                let dev = self.chaos_x - 0.5;
                chaos_p = 0.45 * p.chaos * dev;
                chaos_a = 1.1 * p.chaos * dev;
            }
            let fry_alt = if p.fry > 0.25 && alt > 0.0 { 0.28 * p.fry } else { 0.0 };
            self.cycle_period_scale = clamp(1.0 + p.jitter * self.rng.gauss() + p.diplophonia * 0.08 * alt + chaos_p, 0.55, 1.8);
            self.cycle_amp = js_max(0.15, 1.0 + p.shimmer * self.rng.gauss() - (p.diplophonia * 0.35 + fry_alt) * (if alt > 0.0 { 1.0 } else { 0.0 }) + chaos_a);
        } else {
            let per = js_max(8.0, self.last_period_samples);
            self.phase_est = js_min(0.999, self.phase_est + 1.0 / per);
        }

        // Effective vena-contracta port area: smooth series combination of lower & upper margins
        let (a1, a2) = if asym_on {
            (
                lg * (js_max(0.0, x01 + self.x1) + js_max(0.0, x01 + self.x1_r)),
                lg * (js_max(0.0, x02 + self.x2) + js_max(0.0, x02 + self.x2_r)),
            )
        } else {
            (2.0 * lg * js_max(0.0, x01 + self.x1), 2.0 * lg * js_max(0.0, x02 + self.x2))
        };
        let vib_area = if a1 > 0.0 && a2 > 0.0 {
            (2.0 * a1 * a2) / (a1 + a2 + 1e-6)
        } else {
            0.0
        };

        let osc_energy = (self.x1.abs() + self.x2.abs()) / js_max(0.01, 0.04 * k_body);
        let v_target = if whisper { 0.0 } else { clamp(osc_energy, 0.0, 1.0) };
        self.voice_sm += self.voice_coef * (v_target - self.voice_sm);
        self.voicing = self.voice_sm;

        let statics = p.chink * (1.0 - 0.92 * self.closure_sm) + if whisper { abduct_only } else { 0.0 };
        let area = js_max(0.0, statics + vib_area * self.cycle_amp * (0.55 + 0.55 * self.effort_sm));
        self.area = area;
        area
    }

    #[inline]
    pub fn cycle_phase(&self) -> f64 {
        self.phase_est
    }

    pub fn denormal_states(&self) -> usize {
        [self.x1, self.v1, self.x2, self.v2, self.x1_r, self.v1_r, self.x2_r, self.v2_r, self.dp_sm, self.voice_sm, self.static_sm, self.closure_sm, self.effort_sm]
            .iter()
            .filter(|x| is_denormal(**x))
            .count()
    }

    pub fn flush_tiny(&mut self) {
        tiny(&mut self.x1);
        tiny(&mut self.v1);
        tiny(&mut self.x2);
        tiny(&mut self.v2);
        tiny(&mut self.x1_r);
        tiny(&mut self.v1_r);
        tiny(&mut self.x2_r);
        tiny(&mut self.v2_r);
        tiny(&mut self.dp_sm);
        tiny(&mut self.voice_sm);
        tiny(&mut self.static_sm);
        tiny(&mut self.closure_sm);
        tiny(&mut self.effort_sm);
    }
}
