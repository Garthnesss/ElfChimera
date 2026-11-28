//! Dynamic ventricular (false vocal fold) aerodynamic valve above the glottis.
//!
//! Models supraglottic false-fold / aryepiglottic mucosal oscillation (Titze 1988, 1994; Bailly,
//! Henrich & Pelorson 2010, JASA 128). Tuned near `f0 / 2` with surface-wave phase asymmetry so
//! strong adduction (`growl`) phase-locks with alternating glottal pulses into period-doubled
//! subharmonics (*kargyraa* / rock & blues growl) and feeds intraventricular back-pressure onto
//! the vocal folds.
//!
//! Real time: scalar state variables only, zero heap allocations, denormal-safe.

use crate::airway::network::{is_denormal, tiny};
use crate::math::{PI, clamp, js_max, js_min, smoothstep, sqrt};
use crate::physics::RHO;

const TAU: f64 = 2.0 * PI;

#[derive(Clone, Debug)]
pub struct VentricularValve {
    dt: f64,
    len_scale: f64,
    body_scale: f64,
    /// Performer control `0..1` (`0` = bypassed).
    pub growl: f64,
    /// Lateral displacement (cm) from resting ventricular half-gap.
    y: f64,
    /// Lateral velocity (cm/s).
    v: f64,
    /// Intraventricular pressure (dyn/cm²) between true glottis and false folds.
    pub p_intra: f64,
}

impl VentricularValve {
    pub fn new(fs: f64, fold_length: f64, body_scale: f64) -> Self {
        VentricularValve {
            dt: 1.0 / fs,
            len_scale: clamp(fold_length, 0.45, 1.5),
            body_scale: clamp(body_scale, 0.5, 1.5),
            growl: 0.0,
            y: 0.0,
            v: 0.0,
            p_intra: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.y = 0.0;
        self.v = 0.0;
        self.p_intra = 0.0;
    }

    /// Growl is off: rest the false folds and follow the pharynx, so turning growl back on starts
    /// from the current pressure instead of a stale one (a click).
    #[inline]
    pub fn bypass(&mut self, p_supra: f64) {
        self.y = 0.0;
        self.v = 0.0;
        self.p_intra = p_supra;
    }

    /// Advance one oversampled step given raw glottal area `a_g` (cm²), subglottal pressure `p_sub`,
    /// downstream pharyngeal pressure `p_supra` (dyn/cm²), glottal volume velocity `u_g` (cm³/s),
    /// and instantaneous `f0` (Hz). Returns effective tandem port area (cm²).
    #[inline]
    pub fn step(&mut self, a_g: f64, p_sub: f64, p_supra: f64, u_g: f64, f0: f64) -> f64 {
        let g = clamp(self.growl, 0.0, 1.0);
        if g <= 1e-6 {
            self.p_intra = p_supra;
            return a_g;
        }
        let ks = self.body_scale;
        let k2 = ks * ks;
        let lv = 1.25 * self.len_scale;
        let dv = 0.34 * ks;
        // Resting half-gap narrows from 2.6 mm (open) down to 0.36 mm (pressed growl)
        let y0 = (0.26 * (1.0 - 0.86 * g)) * ks;
        let gap = y0 + self.y;
        let a_v = js_max(0.008 * k2, 2.0 * lv * js_max(0.0, gap));

        // Tandem-orifice pressure division (Bailly et al. 2010) + Titze (1988) mucosal surface-wave
        // phase asymmetry: convergent opening (v > 0) catches positive intraventricular jet pressure,
        // while divergent closing (v < 0) separates and experiences strong Bernoulli suction, pumping
        // self-sustained f0/2 period-doubled oscillation locked to alternating glottal pulses.
        let ag2 = a_g * a_g;
        let av2 = a_v * a_v;
        let ratio = ag2 / (ag2 + av2 + 1e-9);
        let dp_total = js_max(0.0, p_sub - p_supra);
        let p_mid = p_supra + dp_total * ratio;
        let v_jet = u_g / a_v;
        let bernoulli = js_min(0.5 * RHO * v_jet * v_jet, 24000.0);
        self.p_intra = clamp(p_mid, -45000.0, 45000.0);

        let muc = clamp(self.v / (18.0 * ks), -1.0, 1.0);
        let conv = 0.5 + 0.5 * muc;
        let p_wall = clamp(
            conv * (0.85 * dp_total * (0.25 + 0.75 * ratio)) - (1.0 - 0.65 * conv) * (0.95 * bernoulli + 0.20 * dp_total),
            -32000.0,
            32000.0,
        );
        let force = p_wall * lv * dv * (0.35 + 0.95 * g);

        let f_sub = 0.50 * clamp(f0, 45.0, 900.0);
        let omega = TAU * f_sub;
        let m_v = 0.22 * k2;
        let k_v = m_v * omega * omega;
        let mut f_spring = k_v * self.y * (1.0 + 85.0 * self.y * self.y);
        let mut zeta = 0.06 + 0.22 * (1.0 - g);
        if gap < 0.0 {
            f_spring += 4.0 * k_v * gap;
            zeta += 0.95;
        }
        let r_v = 2.0 * zeta * sqrt(m_v * k_v);

        let acc = (force - f_spring - r_v * self.v) / m_v;
        self.v = clamp(self.v + self.dt * acc, -350.0, 350.0);
        self.y = clamp(self.y + self.dt * self.v, -0.32 * ks, 0.42 * ks);

        let gap_new = y0 + self.y;
        let a_v_new = js_max(0.004 * k2, 2.0 * lv * js_max(0.0, gap_new));
        let a_tandem = (a_g * a_v_new) / sqrt(a_g * a_g + a_v_new * a_v_new + 1e-12);
        let mix = smoothstep(0.0, 0.10, g);
        a_g + mix * (a_tandem - a_g)
    }

    pub fn denormal_states(&self) -> usize {
        [self.y, self.v, self.p_intra].iter().filter(|x| is_denormal(**x)).count()
    }

    pub fn flush_tiny(&mut self) {
        tiny(&mut self.y);
        tiny(&mut self.v);
        tiny(&mut self.p_intra);
    }
}
