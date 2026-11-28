//! Human airway: lungs → trachea → glottis → pharynx ─┬─ oral → lips
//!                                                    └─ velum port → nasal (+maxillary sinus) → nostrils
//! plus piriform fossae (closed side branch above the epilarynx).
//! Applies HumanArtic configurations (geometry → area function → tube targets) and manages
//! the turbulence noise sources at constrictions and the teeth.

use crate::airway::network::{AirwayNetwork, Area, LossModel, NoiseSpec, PortSpec, Tube, TubeSpec};
use crate::anatomy::human::{HumanArtic, HumanBody, HumanFrame, HumanVocalTract, rest_tip};
use crate::math::{PI, clamp, cos, exp, js_max, js_min, js_round, smoothstep as smooth, sqrt};
use crate::physics::{C_SOUND, CM_H2O, RHO, WALL_NASAL, WALL_SOFT, WALL_TRACHEA};

/// Selectable fricative aeroacoustics & anterior cavity model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum FricativeModel {
    /// Upstream CHIMERA 2-pole turbulence filter and open dental arch.
    #[default]
    Stock = 0,
    /// Shadle (1985, 1990) + Badin et al. (1995): dynamic sublingual side-branch cavity,
    /// incisor crown baffle, obstacle vs. palatal/velar wall-jet split, and 4-pole jet rolloff.
    Shadle85 = 1,
}

impl FricativeModel {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => FricativeModel::Shadle85,
            _ => FricativeModel::Stock,
        }
    }
}

/// Selectable vocal-tract jaw coupling & high-note resonance tuning model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ResonanceTuning {
    /// Upstream skull-fixed tongue body and pitch-independent vowel targets.
    #[default]
    Off = 0,
    /// Mermelstein (1973) / Maeda (1990) jaw-coupled tongue carriage + Sundberg (1975) high-note F1≥f0 tuning.
    Sundberg75 = 1,
    /// Saltzman & Munhall (1989) Haskins Task-Dynamics constriction synergy + Rothenberg (1968) active voiced-stop cavity expansion.
    Haskins89 = 2,
}

impl ResonanceTuning {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => ResonanceTuning::Sundberg75,
            2 => ResonanceTuning::Haskins89,
            _ => ResonanceTuning::Off,
        }
    }
}

/// The teeth source's band tops out at f = St·u/δ, the jet's speed and eddy size where it meets the
/// teeth. St is of order 1 for a near-circular jet such as /s/ or /ʃ/ (Krane 2005, JASA 118, eq. 13),
/// and 1.0 is that, with no fitted factor. The real speakers' /s/ and /ʃ/ (TSP) start to fall at 0.8-1.0
/// of this model's v/D (hill-climb log, experiments 21, 30 and 32).
const TEETH_STROUHAL: f64 = 1.0;
/// Lower-airway resistance, male (cmH₂O per L/s): what air flowing out of the lungs loses below the
/// modelled trachea. Plethysmography gives 1.3-1.5 from the mouth to the alveoli (DuBois 1956, Fisher
/// 1968), 1.40 in eight young men (Juntendo 1980); about 1/3-1/2 of it is above the mid-trachea (Ferris
/// 1964 and others), in what the tract already models, and the rest is linear up to 2 L/s (Ferris
/// 1964). A woman's 1.87 in the same study is 1.34 times his, about 1/k³ (0.9 → 1.37): Poiseuille's
/// ℓ/r⁴, as resistance goes with 1/lung volume (hill-climb log, experiment 30).
const LOWER_AIRWAY_R: f64 = 0.8;
/// The gas's inertance in the bronchial tree below the trachea, male (g/cm⁴): ρ·Σℓ/A over Weibel's model
/// A is about 4.6 /cm. Body scale k: 1/k, as ℓ/A.
const LOWER_AIRWAY_L: f64 = 5.2e-3;
/// A turbulent mixing layer grows about as δ ≈ 0.17·x (textbook range, Pope 2000, ch. 5), so δ
/// reaches the jet's diameter about 6 D downstream, where a round jet's core ends.
const JET_SPREAD: f64 = 0.17;
/// The narrowest point's frication fades in below this area (cm², at body scale 1, scaled by
/// scale²) and is full below 0.35 of it.
pub const FRICATION_FADE_AREA: f64 = 0.9;
/// The band the teeth source's Re² gain was levelled on (Hz).
const TEETH_LEVEL_HZ: f64 = 5000.0;
const TEETH_HIGHPASS_HZ: f64 = 1200.0;

#[derive(Clone, Copy, Debug)]
pub struct NoiseGains {
    pub glottis: f64,
    pub constriction: f64,
    pub teeth: f64,
}

#[derive(Clone, Debug)]
pub struct HumanAirway {
    pub net: AirwayNetwork,
    pub tract: HumanVocalTract,
    pub body: HumanBody,
    pub trachea: Tube,
    pub pharynx: Tube,
    pub oral: Tube,
    pub nasal: Tube,
    pub fossa: Tube,
    pub sublingual: Tube,
    pub sublingual_port: usize,
    /// Current target cross-sectional area (cm²) of the dynamic sublingual cavity (0 in Stock).
    pub sublingual_area: f64,
    pub fricative_model: FricativeModel,
    /// Decoupled overall supraglottal vocal-tract length multiplier (1.0 = body default).
    pub tract_scale: f64,
    /// Non-uniform pharynx-to-oral length ratio multiplier (1.0 = body default).
    pub pharynx_warp: f64,
    /// Oropharyngeal belting constrictor (0..1; 0 = off).
    pub belt: f64,
    /// Supraglottic aryepiglottic constriction (0..1; 0 = off) for spatial growl/scream shaping.
    pub growl_epilarynx: f64,
    /// Gas path-length scale (<1 for Heliox; 1.0 for Air/SF6).
    pub gas_len_scale: f64,
    /// Tuvan Sygyt harmonic-focusing sublingual cavity opening (0..1; 0 = off).
    pub sygyt_sublingual: f64,
    tr_len_base: f64,
    na_len_base: f64,
    fo_len_base: f64,
    warped_tubes: bool,
    pub lungs: usize,
    pub lung_port: usize,
    /// what the lung port's resistance has over the lower airways' (dyn·s/cm⁵)
    pub lung_port_excess: f64,
    /// one-pole coefficient per internal sample at the corner where the lower airways' inertance
    /// reaches that excess: below it the lungs see the lower airways' resistance, above it the
    /// port's acoustic termination
    pub lung_port_coef: f64,
    pub glottis_port: usize,
    pub velum_port: usize,
    pub rad_lips: usize,
    pub rad_nose: usize,
    pub n_ph: usize,
    pub n_or: usize,
    pub ph_areas: Vec<f64>,
    pub or_areas: Vec<f64>,
    pub ph_min: Vec<f64>,
    pub or_min: Vec<f64>,
    /// the frame of the last `apply` (None before the first)
    pub frame: Option<HumanFrame>,
    pub ph_len: f64,
    pub or_len: f64,
    /// shortest section (cm) the airway's time step allows, at Courant number 0.97: a pharynx or
    /// oral tube is never shorter than its node count times this. (The node counts are sized for
    /// 0.93; the beatbox's raised larynx already reaches 0.954, stably, and stays as it was.)
    pub dx_stable: f64,
    /// noise gains (tunable)
    pub noise_gain: NoiseGains,
    /// max area change rate (cm²/s, body-scaled): a physiological guard against geometric jumps
    pub max_area_rate: f64,
    /// additional rate per cm² of current area (1/s)
    pub area_rate_gain: f64,
    /// The last part of a closure is slower than a release: contact spreads over the palate as
    /// tissue compresses, while a release is ballistic. Sealing at the opening rate drove the air
    /// the articulator displaces through a slit that shut within ~1 ms (an audible click). Below
    /// sealHi cm² the closing rate eases from maxAreaRate down to sealRate, and below sealEase it
    /// slows further (∝ √A) so the seal itself is reached smoothly.
    pub seal_rate: f64,
    pub seal_lo: f64,
    pub seal_hi: f64,
    /// below this area (cm²) the closing rate slows with √A, so the seal is reached smoothly
    pub seal_ease: f64,
    /// Lips part from a point, so their gap and width grow together and the area starts slowly
    /// (cm²/s at contact, reaching maxAreaRate by twice sealLo). Opened at the full rate from the
    /// first sample, the flow's slope stepped up, the release's counterpart of the seal's click: a
    /// /p/ read 6-10 dB over the speakers' below 500 Hz, its first millisecond the loudest.
    pub lip_open_rate: f64,
    /// areas committed at the start of the current control step (slew-limit baseline)
    base: Option<[Vec<f64>; 4]>,
    base_dt: f64,
    noise_list: Vec<NoiseSpec>,
    scratch_frame: HumanFrame,
}

impl HumanAirway {
    /// `fs`: internal sample rate (Hz).
    pub fn new(fs: f64, body: HumanBody) -> Self {
        let k = body.scale;
        let tract = HumanVocalTract::new(body);
        let mut net = AirwayNetwork::new(fs);
        let dx_min = (C_SOUND / fs) / 0.93;
        // node counts from the shortest expected lengths (larynx raised, lips retracted)
        let ph_min_len = 8.7 * k * (0.55 + 0.45 * body.pharynx) - 1.6 * k;
        let or_min_len = 8.3 * k - 1.0 * k;
        let n_ph = (8.0f64).max((ph_min_len / dx_min).floor()) as usize;
        let n_or = (8.0f64).max((or_min_len / dx_min).floor()) as usize;

        let tr_len = 12.0 * k;
        let trachea = net.add_tube(TubeSpec::new("trachea", js_max(6.0, (tr_len / js_max(dx_min, 0.9 * k)).floor()) as usize, tr_len, Area::Uniform(2.5 * k * k)).wall(Some(WALL_TRACHEA)));
        let pharynx = net.add_tube(TubeSpec::new("pharynx", n_ph, 8.8 * k, Area::Uniform(3.0 * k * k)).wall(Some(WALL_SOFT)).radiating(0.25).perimeter(1.25));
        let oral = net.add_tube(TubeSpec::new("oral", n_or, 8.3 * k, Area::Uniform(3.0 * k * k)).wall(Some(WALL_SOFT)).radiating(0.25).perimeter(1.5));
        let na_len = 11.4 * k;
        let n_na = js_max(8.0, (na_len / js_max(dx_min, 0.5 * k)).floor()) as usize;
        let na_areas: Vec<f64> = (0..n_na)
            .map(|i| {
                let u = (i as f64 + 0.5) / n_na as f64;
                let a = if u < 0.18 {
                    2.6
                } else if u < 0.75 {
                    2.0 - 0.6 * (u - 0.18)
                } else if u < 0.9 {
                    1.4
                } else {
                    1.0
                };
                a * k * k
            })
            .collect();
        let nasal = net.add_tube(TubeSpec::new("nasal", n_na, na_len, Area::Profile(na_areas)).wall(Some(WALL_NASAL)).perimeter(3.2).viscous(2.5));
        // three sections where they fit the time step: a child's 1.5 cm fossa in a 64 kHz airway
        // (a 16 or 32 kHz device) had 0.49 cm sections, Courant number 1.09, and the voice rang 3x loud
        let n_fo = js_max(1.0, js_min(3.0, (2.0 * k / dx_min).floor())) as usize;
        let fossa = net.add_tube(TubeSpec::new("piriform", n_fo, 2.0 * k, Area::Uniform(0.9 * k * k)).wall(Some(WALL_SOFT)).perimeter(1.3));

        let lungs = net.add_pressure_node("lungs");
        let tr_a = 2.5 * k * k;
        // half the trachea's characteristic impedance terminates its sound. That's a value for waves,
        // not for the steady flow: at /ʃ/'s 0.5 L/s it took 4 of the lungs' 8 cmH₂O
        let r_ac = (0.5 * RHO * C_SOUND) / tr_a;
        let lung_port = net.add_port(lungs, trachea.first_node(), PortSpec::new(tr_a, 1.0).kinetic(0.0, 0.0).resistance(r_ac));
        let lung_port_excess = r_ac - LOWER_AIRWAY_R * (CM_H2O / 1000.0) / (k * k * k);
        let lung_port_coef = 1.0 - exp((-lung_port_excess * k / LOWER_AIRWAY_L) / fs);
        let glottis_port = net.add_port(trachea.last_node(), pharynx.first_node(), PortSpec::new(0.0, 0.3 * k).kinetic(0.37, 1.0).slit(1.4 * k));
        net.connect(pharynx.last_node(), oral.first_node());
        let velum_port = net.add_port(pharynx.last_node(), nasal.first_node(), PortSpec::new(0.0, 1.0 * k).kinetic(0.3, 0.8));
        // piriform fossae branch off ≈2.6 cm above the glottis
        let fossa_node = pharynx.node(((n_ph - 1) as f64).min(js_round((2.6 / 8.8) * n_ph as f64)) as usize);
        net.connect(fossa_node, fossa.first_node());
        // maxillary sinus (Helmholtz) on the nasal cavity
        let sinus = net.add_cavity("sinus", 14.0 * k * k * k, None);
        net.add_port(nasal.node(js_round(n_na as f64 * 0.45) as usize), sinus, PortSpec::new(0.12 * k * k, 0.5 * k).kinetic(0.0, 0.0).no_half_sections());
        let rad_lips = net.add_radiation(oral.last_node());
        let rad_nose = net.add_radiation(nasal.last_node());
        // Shadle (1985) sublingual cavity: closed side-branch behind the lower incisors, sealed
        // (`area = 0`) in Stock mode and opened dynamically under raised tongue-blade postures in Shadle85.
        let n_sub = js_max(1.0, js_min(2.0, (1.55 * k / dx_min).floor())) as usize;
        let sublingual = net.add_tube(TubeSpec::new("sublingual", n_sub, 1.55 * k, Area::Uniform(0.0)).wall(Some(WALL_SOFT)).perimeter(1.4));
        let sublingual_port = net.add_gated_port(oral.node(n_or.saturating_sub(2)), sublingual.first_node(), PortSpec::new(0.0, 0.35 * k).kinetic(0.25, 0.8));
        net.finalize();
        HumanAirway {
            net,
            tract,
            body,
            trachea,
            pharynx,
            oral,
            nasal,
            fossa,
            sublingual,
            sublingual_port,
            sublingual_area: 0.0,
            fricative_model: FricativeModel::Stock,
            tract_scale: 1.0,
            pharynx_warp: 1.0,
            belt: 0.0,
            growl_epilarynx: 0.0,
            gas_len_scale: 1.0,
            sygyt_sublingual: 0.0,
            tr_len_base: tr_len,
            na_len_base: na_len,
            fo_len_base: 2.0 * k,
            warped_tubes: false,
            lungs,
            lung_port,
            lung_port_excess,
            lung_port_coef,
            glottis_port,
            velum_port,
            rad_lips,
            rad_nose,
            n_ph,
            n_or,
            ph_areas: vec![0.0; n_ph],
            or_areas: vec![0.0; n_or],
            ph_min: vec![0.0; n_ph],
            or_min: vec![0.0; n_or],
            frame: None,
            ph_len: 8.8,
            or_len: 8.3,
            dx_stable: (C_SOUND / fs) / 0.97,
            noise_gain: NoiseGains { glottis: 3.2e-6, constriction: 1.364e-6, teeth: 3.0e-6 },
            max_area_rate: 45.0,
            area_rate_gain: 40.0,
            seal_rate: 5.0,
            seal_lo: 0.03,
            seal_hi: 0.4,
            seal_ease: 0.03,
            lip_open_rate: 7.0,
            base: None,
            base_dt: 0.0,
            noise_list: Vec::with_capacity(8),
            scratch_frame: HumanFrame::with_capacity(),
        }
    }

    /// Internal branch index helpers
    #[inline]
    pub fn branch_of(&self, t: Tube, i: isize) -> usize {
        t.branch(i.clamp(0, t.n as isize - 2) as usize)
    }

    /// Switch active boundary-loss, fricative aeroacoustics, and jaw-resonance models without allocating.
    pub fn set_physics_models(&mut self, loss: LossModel, fric: FricativeModel, res: ResonanceTuning) {
        self.net.loss_model = loss;
        self.fricative_model = fric;
        let shadle = fric == FricativeModel::Shadle85;
        let sygyt = self.sygyt_sublingual > 1e-6;
        self.net.sublingual_active = shadle || sygyt;
        self.tract.incisor_baffle = shadle;
        self.tract.jaw_tongue_coupling = res != ResonanceTuning::Off;
        if !shadle && !sygyt {
            self.sublingual_area = 0.0;
            let zeros = [0.0; 2];
            self.net.set_tube_targets(self.sublingual, &zeros[..self.sublingual.n], None, None);
            self.net.set_port_target(self.sublingual_port, 0.0);
        }
    }

    /// Update decoupled vocal-tract length warp and oropharyngeal belt constrictor without allocating.
    pub fn set_warp_and_belt(&mut self, tract_scale: f64, pharynx_warp: f64, belt: f64) {
        self.tract_scale = clamp(tract_scale, 0.48, 1.85);
        self.pharynx_warp = clamp(pharynx_warp, 0.55, 1.65);
        self.belt = clamp(belt, 0.0, 1.0);
    }

    /// Geometry → targets for the next block. `dt > 0` enables slew limiting.
    pub fn apply(&mut self, a: &HumanArtic, dt: f64) -> &HumanFrame {
        if dt > 0.0 {
            let base = self.base.get_or_insert_with(|| [vec![0.0; self.n_ph], vec![0.0; self.n_or], vec![0.0; self.n_ph], vec![0.0; self.n_or]]);
            base[0].copy_from_slice(&self.ph_areas);
            base[1].copy_from_slice(&self.or_areas);
            base[2].copy_from_slice(&self.ph_min);
            base[3].copy_from_slice(&self.or_min);
        }
        self.base_dt = dt;
        self.commit(a, dt)
    }

    /// Recompute the geometry within the same control step (after a contact correction moved an
    /// articulator), still slew-limited against the areas the step started from: re-applying
    /// without the limit let closures appear within one block, a pressure and output spike.
    pub fn reapply(&mut self, a: &HumanArtic) -> &HumanFrame {
        self.commit(a, self.base_dt)
    }

    fn commit(&mut self, a: &HumanArtic, dt: f64) -> &HumanFrame {
        // compute into the frame kept from last time (its buffers are reused)
        let mut f = self.frame.take().unwrap_or_else(|| core::mem::take(&mut self.scratch_frame));
        self.tract.compute(a, &mut f);
        let (ph_len, or_len) = self.tract.resample(a, &f, &mut self.ph_areas, &mut self.or_areas, Some(&mut self.ph_min), Some(&mut self.or_min));
        if self.belt > 1e-6 {
            // Titze & Worley (2009) / Chiba & Kajiyama (1941): belting narrows the lower pharynx
            // near the glottal pressure antinode (u ∈ [0.04, 0.54]) while the oral cavity flares,
            // turning the tract into a divergent megaphonic horn that raises F1 by 120–250 Hz.
            let b = self.belt;
            let n = self.n_ph;
            for i in 0..n {
                let u = (i as f64 + 0.5) / n as f64;
                if u > 0.04 && u < 0.54 {
                    let w = 0.5 - 0.5 * cos(2.0 * PI * (u - 0.04) / 0.50);
                    let scale = 1.0 - 0.58 * b * w;
                    self.ph_areas[i] *= scale;
                    self.ph_min[i] *= scale;
                }
            }
        }
        if self.growl_epilarynx > 1e-6 {
            // Spatial aryepiglottic sphincter constriction ~2.5 cm above the glottis
            let ge = clamp(self.growl_epilarynx, 0.0, 1.0);
            let s = 1.0 - 0.52 * ge;
            for i in 1..=2.min(self.n_ph.saturating_sub(1)) {
                self.ph_areas[i] *= s;
                self.ph_min[i] *= s;
            }
        }
        if dt > 0.0
            && let Some(base) = &self.base
        {
            // both section areas and sub-section minima are rate-limited: the minima set the jet
            // (Borda–Carnot) losses ∝ 1/A², so a fast drop chokes the flow within a block
            // rate limit grows with cross-section: wide cavities reshape fast, narrow constrictions
            // (lateral extent ~1–2 cm) open and close at physiological rates (sets burst sharpness)
            let k2 = self.body.scale * self.body.scale;
            let open_r = self.max_area_rate * k2;
            let gain = self.area_rate_gain;
            let seal_r = self.seal_rate * k2;
            let lo = self.seal_lo * k2;
            let hi = self.seal_hi * k2;
            let ease = self.seal_ease * k2;
            // closing rate at area A: the release rate eased down to the seal rate near contact,
            // and in the last part slowing with √A, so the area (and the jet through it, ∝ A) comes
            // to rest at the seal instead of stopping dead: at a constant rate the flow's slope
            // dropped to zero at once, a step in the radiated pressure (an audible click)
            let close_r = |area: f64| -> f64 {
                if area < ease {
                    return seal_r * sqrt(js_max(0.0, area) / ease);
                }
                let u = if area <= lo {
                    0.0
                } else if area >= hi {
                    1.0
                } else {
                    (area - lo) / (hi - lo)
                };
                seal_r + (open_r - seal_r) * u * u * (3.0 - 2.0 * u)
            };
            let lip_r = self.lip_open_rate * k2;
            // opening rate of section i at area A: the sections ahead of the teeth are the lips'
            let open_rate = |i: usize, lips_from: usize, area: f64| -> f64 { if i < lips_from { open_r } else { lip_r + (open_r - lip_r) * smooth(lo, 2.0 * lo, area) } };
            let clamp_arr = |cur: &mut [f64], old: &[f64], mins: &mut [f64], old_mins: &[f64], lips_from: usize| {
                for i in 0..cur.len() {
                    let d = cur[i] - old[i];
                    if d > 0.0 {
                        let lim = (open_rate(i, lips_from, old[i]) + gain * cur[i]) * dt;
                        if d > lim {
                            cur[i] = old[i] + lim;
                        }
                    } else {
                        let lim = (close_r(old[i]) + gain * old[i]) * dt;
                        if d < -lim {
                            cur[i] = old[i] - lim;
                        }
                    }
                    let dm = mins[i] - old_mins[i];
                    if dm > 0.0 {
                        let lim_m = (open_rate(i, lips_from, old_mins[i]) + gain * mins[i]) * dt;
                        if dm > lim_m {
                            mins[i] = old_mins[i] + lim_m;
                        }
                    } else {
                        let lim_m = (close_r(old_mins[i]) + gain * old_mins[i]) * dt;
                        if dm < -lim_m {
                            mins[i] = old_mins[i] - lim_m;
                        }
                    }
                    if mins[i] > cur[i] {
                        mins[i] = cur[i];
                    }
                    if mins[i] < 0.0 {
                        mins[i] = 0.0;
                    }
                }
            };
            clamp_arr(&mut self.ph_areas, &base[0], &mut self.ph_min, &base[2], usize::MAX);
            let lips_from = (self.or_areas.len() as f64 * (1.0 - (f.lip_s - f.teeth_s) / or_len)) as usize;
            clamp_arr(&mut self.or_areas, &base[1], &mut self.or_min, &base[3], lips_from);
        }
        // A pose past the expected extremes (the tongue pressed into the floor of the mouth moves
        // the pharynx/oral split forward: issue #50, a 5.3 cm oral tube) made sections shorter than
        // one time step allows: Courant number 1.24, a self-oscillating airway that squealed at the
        // limiter with the voice off. Such a tube is stretched instead; poses in range are unchanged.
        // Only the network gets the stretch: ph_len/or_len stay anatomical, since the noise sources
        // (against the teeth) and the UI's overlays map sections to places in the head with them.
        self.ph_len = ph_len;
        self.or_len = or_len;
        let ts = self.tract_scale * self.gas_len_scale;
        let warp_active = (ts - 1.0).abs() > 1e-6 || (self.pharynx_warp - 1.0).abs() > 1e-6;
        let (ph_target_len, or_target_len) = if warp_active {
            let pw = self.pharynx_warp;
            let tr_sim = js_max(self.tr_len_base * self.gas_len_scale, self.trachea.n as f64 * self.dx_stable);
            let na_sim = js_max(self.na_len_base * ts, self.nasal.n as f64 * self.dx_stable);
            let fo_sim = js_max(self.fo_len_base * ts, self.fossa.n as f64 * self.dx_stable);
            self.net.set_tube_length(self.trachea, tr_sim);
            self.net.set_tube_length(self.nasal, na_sim);
            self.net.set_tube_length(self.fossa, fo_sim);
            self.warped_tubes = true;
            (ph_len * ts * pw, or_len * ts / sqrt(pw))
        } else {
            if self.warped_tubes {
                self.net.set_tube_length(self.trachea, self.tr_len_base);
                self.net.set_tube_length(self.nasal, self.na_len_base);
                self.net.set_tube_length(self.fossa, self.fo_len_base);
                self.warped_tubes = false;
            }
            (ph_len, or_len)
        };
        let ph_sim = js_max(ph_target_len, self.n_ph as f64 * self.dx_stable);
        let or_sim = js_max(or_target_len, self.n_or as f64 * self.dx_stable);
        self.net.set_tube_targets(self.pharynx, &self.ph_areas, Some(ph_sim), Some(&self.ph_min));
        self.net.set_tube_targets(self.oral, &self.or_areas, Some(or_sim), Some(&self.or_min));
        self.net.set_port_target(self.velum_port, f.velum_port);
        if self.fricative_model == FricativeModel::Shadle85 || self.sygyt_sublingual > 1e-6 {
            // Shadle (1985) / Espy-Wilson (1992): elevating and retracting the tongue tip/blade
            // opens a sublingual cavity behind the lower teeth (~2.5-3.4 kHz side-branch pole/zero).
            let k2 = self.body.scale * self.body.scale;
            let rest = rest_tip(a.jaw, a.tb_x, a.tb_y);
            let lift = smooth(0.25, 1.15, a.tt_y - rest.y);
            let space = clamp((1.0 - smooth(5.65, 6.95, a.tt_x)) + 0.55 * a.tt_curl, 0.0, 1.0);
            let sub_open = js_max(lift * (0.20 + 0.80 * space), self.sygyt_sublingual * 0.90);
            let sub_area = if sub_open > 0.02 { (0.15 + 0.95 * sub_open) * k2 } else { 0.0 };
            self.sublingual_area = sub_area;
            let sub_arr = [sub_area; 2];
            self.net.set_tube_targets(self.sublingual, &sub_arr[..self.sublingual.n], None, None);
            self.net.set_port_target(self.sublingual_port, 0.58 * k2 * sub_open);
        }
        self.update_noise(&f);
        self.frame = Some(f);
        self.frame.as_ref().unwrap()
    }

    /// Register turbulence sources: glottis, narrowest supraglottal constriction, teeth obstacle.
    fn update_noise(&mut self, f: &HumanFrame) {
        let g = self.noise_gain;
        let shadle = self.fricative_model == FricativeModel::Shadle85;
        let poles = if shadle { 4 } else { 2 };
        let mut list = core::mem::take(&mut self.noise_list);
        list.clear();
        // aspiration: jet from the glottis hits the epilarynx/ventricular region
        list.push(NoiseSpec::new(self.glottis_port, self.branch_of(self.pharynx, 1), self.branch_of(self.trachea, self.trachea.n as isize - 2), g.glottis).band(3500.0, 300.0));
        // narrowest open point in pharynx+oral (global position index p over concatenated tubes)
        let (n_ph, n_or) = (self.n_ph, self.n_or);
        let mut min_a = f64::INFINITY;
        let mut min_i: isize = -1;
        for i in 0..n_ph + n_or {
            let area = if i < n_ph { self.ph_min[i] } else { self.or_min[i - n_ph] };
            if area > 0.0 && area < min_a {
                min_a = area;
                min_i = i as isize;
            }
        }
        // narrowest open point: its jet makes frication noise. Every weight below is a smooth function
        // of geometry so sources fade in/out instead of toggling (toggling = audible noise bursts).
        let k2 = self.body.scale * self.body.scale;
        let w_area = if min_i >= 0 { 1.0 - smooth(0.35 * k2, FRICATION_FADE_AREA * k2, min_a) } else { 0.0 };
        if w_area > 0.0 {
            let n_ph_i = n_ph as isize;
            let n_tot = (n_ph + n_or) as isize;
            let dx_ph = self.ph_len / n_ph as f64;
            let dx_or = self.or_len / n_or as f64;
            // global index n_ph is the oral tube's first section (the pharynx's last node is joined
            // to the oral tube's first): mapping it to no branch dropped the source whenever the
            // narrowest point, or its reach, landed just past the velum (#124)
            let to_branch = |gi: isize| -> isize {
                if gi < n_ph_i {
                    self.branch_of(self.pharynx, gi) as isize
                } else {
                    self.branch_of(self.oral, gi - n_ph_i) as isize
                }
            };
            let dx = if min_i < n_ph_i { dx_ph } else { dx_or };
            let off = js_max(1.0, js_round((0.9 * self.body.scale) / dx)) as isize;
            let src = to_branch(min_i.min(n_tot - 2));
            let fwd = to_branch((n_tot - 2).min(min_i + off));
            let bwd = to_branch(0.max(min_i - off));
            if src >= 0 && fwd >= 0 && bwd >= 0 {
                let s_min = if min_i < n_ph_i { (min_i as f64 + 0.5) * dx_ph } else { self.ph_len + ((min_i - n_ph_i) as f64 + 0.5) * dx_or };
                let behind = (f.teeth_s - s_min) / self.body.scale;
                if shadle {
                    // Shadle (1990) / Badin et al. (1995): palatal, velar and uvular constrictions
                    // (`behind > 2.6 cm`, e.g. [ç, x, χ]) form a curved grazing wall-jet ~8 dB louder
                    // and brighter than a free lip/blade spoiler, rescuing them from glottal aspiration.
                    let wall_jet = smooth(2.6, 4.4, behind);
                    let lip_spoiler = 1.0 - smooth(0.4, 1.2, behind);
                    let c_gain = g.constriction * w_area * (1.0 + 1.85 * wall_jet - 0.15 * lip_spoiler);
                    let c_top = 2600.0 + 1300.0 * wall_jet + 1200.0 * lip_spoiler;
                    list.push(NoiseSpec::new(src as usize, fwd as usize, bwd as usize, c_gain).band(c_top, 350.0).poles(4));
                } else {
                    list.push(NoiseSpec::new(src as usize, fwd as usize, bwd as usize, g.constriction * w_area).band(2600.0, 350.0));
                }
                // obstacle source: a narrow anterior jet impinging on the incisors (sibilants)
                // a jet that leaves its channel at the teeth doesn't strike them: /θ/'s narrowest section
                // sits 0.7-0.9 cm behind them, /s/'s 1.8-1.9 (hill-climb log, experiment 30)
                let w_dist = smooth(1.0, 1.5, behind) * (1.0 - smooth(2.6, 4.0, behind));
                let w_jet = 1.0 - smooth(0.2 * k2, 0.5 * k2, min_a);
                let wt = w_dist * w_jet;
                if wt > 1e-3 {
                    let teeth_i = n_ph_i + js_min((n_or - 2) as f64, js_max(0.0, js_round((f.teeth_s - self.ph_len) / dx_or))) as isize;
                    let tb = to_branch(teeth_i);
                    if tb >= 0 {
                        let a_jet = js_max(self.net.branch_area[src as usize], 1e-6);
                        let v_jet = self.net.u[src as usize].abs() / a_jet;
                        let d_jet = 2.0 * sqrt(a_jet / PI);
                        let eddy = js_max(d_jet, JET_SPREAD * (f.teeth_s - s_min));
                        let st = if shadle { 1.12 } else { TEETH_STROUHAL };
                        let eff = if shadle { 1.32 } else { 1.0 };
                        let top = st * (v_jet * d_jet / (eddy * eddy));
                        let spread = sqrt(TEETH_LEVEL_HZ / js_max(top, TEETH_HIGHPASS_HZ));
                        list.push(NoiseSpec::new(src as usize, tb as usize, bwd as usize, g.teeth * eff * wt * spread).band(top, TEETH_HIGHPASS_HZ).poles(poles));
                    }
                }
            }
        }
        self.net.set_noise_sources(&list);
        self.noise_list = list;
    }
}
