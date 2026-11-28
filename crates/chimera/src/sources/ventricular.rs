//! Dynamic supraglottic ventricular & aryepiglottic distortion engine.
//!
//! Supports four distinct physical extreme-vocal regimes above the true vocal folds:
//! 0. `Kargyraa`: Bailly, Henrich & Pelorson (2010) / Titze (1988) false-fold period-doubled &
//!    period-tripled subharmonic lock (`f0/2` & `f0/3`) with warm mucosal slap impulses.
//! 1. `Aryepiglottic`: Sakakibara (2004) / Aaen et al. (2020, 2024) pitch-independent `50–85 Hz`
//!    fleshy aryepiglottic sphincter flap + pulsed turbulent `Re²` jet roar and wet rattle above
//!    a clean melodic glottal pitch.
//! 2. `Bifurcation`: Nonlinear coupled logistic-attractor instability driving harsh subharmonic and
//!    chaotic mucosal collisions.
//! 3. `FryScream`: Tight supraglottic compression (`115–190 Hz`) + bright `900–5200 Hz` scream
//!    turbulence dipole (paired with Riemann rarefaction wave steepening in `AirwayNetwork`).
//!
//! Real time: scalar state variables only, zero heap allocations, denormal-safe.

use crate::airway::network::{is_denormal, tiny};
use crate::math::{PI, Rng, clamp, exp, js_max, js_min, sin, smoothstep, sqrt};
use crate::physics::RHO;

const TAU: f64 = 2.0 * PI;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum GrowlMode {
    /// Bailly (2010) / Titze (1988): f0/2 & f0/3 Kargyraa subharmonic false-fold lock.
    #[default]
    Kargyraa = 0,
    /// Sakakibara (2004) / Aaen (2024): pitch-independent ~68 Hz aryepiglottic flap + pulsed jet roar.
    Aryepiglottic = 1,
    /// Nonlinear coupled logistic-attractor bifurcation & chaos.
    Bifurcation = 2,
    /// High-compression 115–190 Hz fry scream + bright turbulent scream dipole.
    FryScream = 3,
}

impl GrowlMode {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => GrowlMode::Aryepiglottic,
            2 => GrowlMode::Bifurcation,
            3 => GrowlMode::FryScream,
            _ => GrowlMode::Kargyraa,
        }
    }
}

#[derive(Clone, Debug)]
pub struct VentricularValve {
    dt: f64,
    len_scale: f64,
    body_scale: f64,
    /// Performer control `0..1` (`0` = bypassed).
    pub growl: f64,
    /// Active extreme-vocal distortion regime.
    pub mode: GrowlMode,
    /// Lateral displacement (cm) from resting ventricular/aryepiglottic half-gap.
    y: f64,
    /// Lateral velocity (cm/s).
    v: f64,
    /// Intraventricular pressure (dyn/cm²) between true glottis and supraglottic valve.
    pub p_intra: f64,
    rng: Rng,
    chaos_x: f64,
    flutter_phase: f64,
    prev_gap_pos: bool,
    slap_lp: f64,
    roar_hp: f64,
    roar_lp1: f64,
    roar_lp2: f64,
    hp_karg: f64,
    lp_karg: f64,
    hp_arye: f64,
    lp_arye: f64,
    hp_scrm: f64,
    lp_scrm: f64,
    slap_coef: f64,
}

impl VentricularValve {
    pub fn new(fs: f64, fold_length: f64, body_scale: f64) -> Self {
        VentricularValve {
            dt: 1.0 / fs,
            len_scale: clamp(fold_length, 0.45, 1.5),
            body_scale: clamp(body_scale, 0.5, 1.5),
            growl: 0.0,
            mode: GrowlMode::Kargyraa,
            y: 0.0,
            v: 0.0,
            p_intra: 0.0,
            rng: Rng::new(0x5A1C_2010),
            chaos_x: 0.41,
            flutter_phase: 0.0,
            prev_gap_pos: true,
            slap_lp: 0.0,
            roar_hp: 0.0,
            roar_lp1: 0.0,
            roar_lp2: 0.0,
            hp_karg: exp(-TAU * 180.0 / fs),
            lp_karg: 1.0 - exp(-TAU * 1650.0 / fs),
            hp_arye: exp(-TAU * 420.0 / fs),
            lp_arye: 1.0 - exp(-TAU * 3800.0 / fs),
            hp_scrm: exp(-TAU * 900.0 / fs),
            lp_scrm: 1.0 - exp(-TAU * 5400.0 / fs),
            slap_coef: 1.0 - exp(-TAU * 950.0 / fs),
        }
    }

    pub fn reset(&mut self) {
        self.y = 0.0;
        self.v = 0.0;
        self.p_intra = 0.0;
        self.prev_gap_pos = true;
        self.slap_lp = 0.0;
        self.roar_hp = 0.0;
        self.roar_lp1 = 0.0;
        self.roar_lp2 = 0.0;
    }

    pub fn reseed(&mut self, seed: u32) {
        self.rng = Rng::new(seed ^ 0x5A1C_2010);
        self.flutter_phase = ((seed >> 4) & 0xff) as f64 / 256.0;
    }

    /// Advance one oversampled step given raw glottal area `a_g` (cm²), subglottal pressure `p_sub`,
    /// downstream pharyngeal pressure `p_supra` (dyn/cm²), glottal volume velocity `u_g` (cm³/s),
    /// instantaneous `f0` (Hz), and gas density scale `rho_scale` (1.0 = air).
    /// Returns `(effective_glottal_area, supraglottic_pressure_source)` where the second element
    /// injects pulsed aryepiglottic jet roar & mucosal slap into the epilarynx (`pharynx.branch(1)`).
    #[inline]
    pub fn step(&mut self, a_g: f64, p_sub: f64, p_supra: f64, u_g: f64, f0: f64, rho_scale: f64) -> (f64, f64) {
        let g = clamp(self.growl, 0.0, 1.0);
        if g <= 1e-6 {
            self.p_intra = p_supra;
            return (a_g, 0.0);
        }
        let ks = self.body_scale;
        let k2 = ks * ks;
        let lv = 1.25 * self.len_scale;
        let dv = 0.34 * ks;
        let y0_rest = match self.mode {
            GrowlMode::FryScream => 0.20 * (1.0 - 0.90 * g),
            _ => 0.26 * (1.0 - 0.86 * g),
        };
        let y0 = y0_rest * ks;
        let gap = y0 + self.y;
        let a_v = js_max(0.006 * k2, 2.0 * lv * js_max(0.0, gap));

        let ag2 = a_g * a_g;
        let av2 = a_v * a_v;
        let ratio = ag2 / (ag2 + av2 + 1e-9);
        let dp_total = js_max(0.0, (p_sub - p_supra).abs());
        let p_mid = p_supra + (p_sub - p_supra) * ratio;
        let rho_eff = RHO * rho_scale;
        let v_jet = u_g / a_v;
        let bernoulli = js_min(0.5 * rho_eff * v_jet * v_jet, 32000.0);
        self.p_intra = clamp(p_mid, -48000.0, 48000.0);

        let muc = clamp(self.v / (18.0 * ks), -1.0, 1.0);
        let conv = 0.5 + 0.5 * muc;
        let p_wall = clamp(
            conv * (0.88 * dp_total * (0.25 + 0.75 * ratio)) - (1.0 - 0.65 * conv) * (0.95 * bernoulli + 0.20 * dp_total),
            -36000.0,
            36000.0,
        );
        let force = p_wall * lv * dv * (0.35 + 1.05 * g);

        self.flutter_phase += 4.7 * self.dt;
        if self.flutter_phase >= 1.0 {
            self.flutter_phase -= 1.0;
        }
        let f_clean = clamp(f0, 45.0, 900.0);
        let f_sub = match self.mode {
            GrowlMode::Kargyraa => {
                let div = if g > 0.68 { 0.3333 } else { 0.50 };
                div * f_clean
            }
            GrowlMode::Aryepiglottic => (68.0 * (1.0 + 0.14 * sin(TAU * self.flutter_phase))) / ks,
            GrowlMode::Bifurcation => {
                let r = 3.52 + 0.45 * g;
                self.chaos_x = r * self.chaos_x * (1.0 - self.chaos_x);
                if !(self.chaos_x > 0.0 && self.chaos_x < 1.0) {
                    self.chaos_x = 0.41;
                }
                0.42 * f_clean * (0.78 + 0.44 * self.chaos_x)
            }
            GrowlMode::FryScream => (115.0 + 75.0 * g) / ks,
        };
        let omega = TAU * f_sub;
        let m_v = 0.22 * k2;
        let k_v = m_v * omega * omega;
        let mut f_spring = k_v * self.y * (1.0 + 85.0 * self.y * self.y);
        let mut zeta = match self.mode {
            GrowlMode::Bifurcation => 0.045 + 0.16 * (1.0 - g),
            GrowlMode::FryScream => 0.055 + 0.15 * (1.0 - g),
            _ => 0.06 + 0.22 * (1.0 - g),
        };
        if gap < 0.0 {
            f_spring += 4.2 * k_v * gap;
            zeta += 0.95;
        }
        let r_v = 2.0 * zeta * sqrt(m_v * k_v);

        let acc = (force - f_spring - r_v * self.v) / m_v;
        self.v = clamp(self.v + self.dt * acc, -380.0, 380.0);
        self.y = clamp(self.y + self.dt * self.v, -0.32 * ks, 0.42 * ks);

        let gap_new = y0 + self.y;
        let gap_pos = gap_new > 0.0;
        let slap_hit = if self.prev_gap_pos && !gap_pos {
            clamp(self.v.abs() / (140.0 * ks), 0.1, 1.4)
        } else {
            0.0
        };
        self.prev_gap_pos = gap_pos;
        self.slap_lp += self.slap_coef * (slap_hit - self.slap_lp);

        let a_v_new = js_max(0.004 * k2, 2.0 * lv * js_max(0.0, gap_new));
        let a_tandem = (a_g * a_v_new) / sqrt(a_g * a_g + a_v_new * a_v_new + 1e-12);
        let mix = match self.mode {
            // Aryepiglottic distortion preserves clean melodic glottal pitch underneath
            GrowlMode::Aryepiglottic => 0.55 * smoothstep(0.0, 0.20, g),
            _ => smoothstep(0.0, 0.10, g),
        };
        let a_eff = a_g + mix * (a_tandem - a_g);

        // Pulsed supraglottic jet roar + mucosal slap dipole injected into epilarynx (`pharynx.branch(1)`)
        let (hp_c, lp_c, roar_gain, slap_gain) = match self.mode {
            GrowlMode::Kargyraa => (self.hp_karg, self.lp_karg, 0.25, 0.85),
            GrowlMode::Aryepiglottic => (self.hp_arye, self.lp_arye, 1.35, 1.15),
            GrowlMode::Bifurcation => (self.hp_arye, self.lp_arye, 0.95, 1.00),
            GrowlMode::FryScream => (self.hp_scrm, self.lp_scrm, 1.55, 0.70),
        };
        let w = self.rng.bipolar() * 1.732;
        self.roar_hp += (1.0 - hp_c) * (w - self.roar_hp);
        let hp_sig = w - self.roar_hp;
        self.roar_lp1 += lp_c * (hp_sig - self.roar_lp1);
        self.roar_lp2 += lp_c * (self.roar_lp1 - self.roar_lp2);

        let jet_norm = clamp((u_g.abs() / a_v_new) / 2600.0, 0.0, 1.6);
        let roar_env = g * g * jet_norm * jet_norm * (0.35 + 0.65 * (0.5 + 0.5 * muc));
        let supra_psrc = clamp(
            (roar_gain * roar_env * self.roar_lp2 + slap_gain * g * self.slap_lp) * 9500.0 * rho_scale,
            -22000.0,
            22000.0,
        );
        (a_eff, supra_psrc)
    }

    pub fn denormal_states(&self) -> usize {
        [self.y, self.v, self.p_intra, self.slap_lp, self.roar_hp, self.roar_lp1, self.roar_lp2]
            .iter()
            .filter(|x| is_denormal(**x))
            .count()
    }

    pub fn flush_tiny(&mut self) {
        tiny(&mut self.y);
        tiny(&mut self.v);
        tiny(&mut self.p_intra);
        tiny(&mut self.slap_lp);
        tiny(&mut self.roar_hp);
        tiny(&mut self.roar_lp1);
        tiny(&mut self.roar_lp2);
    }
}
