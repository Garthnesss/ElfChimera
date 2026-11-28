//! Real-time human voice: lungs → parametric glottis → articulated airway, rendered at an
//! oversampled internal rate and decimated. The same code renders in real time (the browser's
//! AudioWorklet, a DAW's audio thread) and offline, sample for sample.

use super::human_airway::{FricativeModel, HumanAirway, ResonanceTuning};
use super::wakita::WakitaFollower;
use crate::airway::decimator::Decimator;
use crate::airway::network::{LossModel, WallMaterial};
use crate::anatomy::geom::Vec2;
use crate::anatomy::human::{ArticKey, ArticPatch, BODY_MALE, HumanBody, N_ARTIC};
use crate::control::articulators::ArticulatorBank;
use crate::control::score::{Blended, ControlKey, Gesture, GestureScore, Label, N_CONTROL};
use crate::math::{PI, clamp, exp, js_max, js_min, js_sign, js_trunc_i32, pow, sin, sqrt, tanh};
use crate::physics::CM_H2O;
use crate::sources::glottis::GlottisModel;
use crate::sources::syrinx::SyrinxLabia;
use crate::sources::two_mass::TwoMassGlottis;
use crate::sources::valves::LipReed;
use crate::sources::ventricular::{GrowlMode, VentricularValve};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSource {
    /// target fundamental frequency (Hz)
    pub f0: f64,
    /// pitch glide time constant (s)
    pub glide: f64,
    /// lung pressure while breathing out (cmH2O); negative = ingressive
    pub pressure: f64,
    /// 0..1 breathy (abducted, chink)
    pub breathiness: f64,
    /// 0 lax … 1 pressed
    pub tension: f64,
    /// vocal fry 0..1
    pub fry: f64,
    /// jitter / shimmer / period doubling 0..1
    pub roughness: f64,
    pub vibrato_depth: f64,
    pub vibrato_rate: f64,
    /// random pitch drift (cents)
    pub drift: f64,
    /// false → whisper (no fold vibration)
    pub voiced: bool,
    /// 0 dark … 1 bright: how abruptly the folds close, at any tension. The default (0.25) leaves
    /// it to tension; it sits low because a spoken or sung voice already closes nearly as softly as
    /// the model can, so there is little room to darken and a lot to brighten.
    #[serde(default = "default_brightness")]
    pub brightness: f64,
    /// 0 = Stock Cosine, 1 = Fant LF '85, 2 = Two-Mass '72/'95
    #[serde(default)]
    pub glottis_model: u8,
    /// 0 = Stock (700 Hz), 1 = Kirchhoff–Sondhi '87 (√ω visco-thermal)
    #[serde(default)]
    pub loss_model: u8,
    /// 0 = Stock, 1 = Shadle '85 (sublingual cavity + incisor baffle + wall-jet + 4-pole)
    #[serde(default)]
    pub fricative_model: u8,
    /// 0 = Off, 1 = Sundberg '75 / Maeda '90 (jaw-tongue coupling + high-note F1≥f0)
    #[serde(default)]
    pub resonance_tuning: u8,
    /// Decoupled vocal-tract length multiplier (1.0 = body default, <1 = Elf/Pixie, >1 = Giant)
    #[serde(default = "default_one")]
    pub tract_scale: f64,
    /// Non-uniform pharynx-to-oral length ratio (1.0 = body default)
    #[serde(default = "default_one")]
    pub pharynx_warp: f64,
    /// Oropharyngeal belting constrictor + mouth horn flare 0..1
    #[serde(default)]
    pub belt: f64,
    /// Dynamic ventricular false-fold subharmonic growl 0..1
    #[serde(default)]
    pub growl: f64,
    /// Throat/cheek wall contact-mic sub-fundamental blend 0..1
    #[serde(default)]
    pub throat_mic: f64,
    /// Second-bronchus pitch interval in semitones (-12..+12) when `GlottisModel::Syrinx` is active
    #[serde(default)]
    pub syrinx_interval: f64,
    /// Heil 1973 physical talkbox carrier mix (0 = normal glottis, 1 = external sidechain / PolyBLEP hose driver)
    #[serde(default)]
    pub talkbox: f64,
    /// Growl distortion regime: 0 Kargyraa '01, 1 Aryepiglottic '04, 2 Bifurcation '95, 3 Fry Scream '96
    #[serde(default)]
    pub growl_mode: u8,
    /// Steinecke & Herzel (1995) left-right vocal-fold asymmetry (0..1)
    #[serde(default)]
    pub asymmetry: f64,
    /// Tuvan Sygyt harmonic overtone laser lock (0..1)
    #[serde(default)]
    pub overtone_focus: f64,
    /// Atmosphere gas mixture (-1 = SF6 heavy demon gas, 0 = Air, +1 = Heliox)
    #[serde(default)]
    pub atmosphere: f64,
    /// Throat wall material (0 Flesh, 1 Bullfrog Sac, 2 Carved Bone, 3 Bronze Cyborg)
    #[serde(default)]
    pub wall_material: u8,
    /// Ingressive ("inhaled") phonation (0 = Exhale, 1 = Inhale)
    #[serde(default)]
    pub ingressive: u8,
    /// Character / Age "Voice DNA" macro (-1 = Sprite/Child .. 0 = Stock .. +1 = Cave Elder)
    #[serde(default)]
    pub voice_dna: f64,
    /// Wakita (1973) live sidechain mouth puppeteer mix (0..1)
    #[serde(default)]
    pub shadow_puppet: f64,
}

fn default_brightness() -> f64 {
    DEFAULT_SOURCE.brightness
}

fn default_one() -> f64 {
    1.0
}

/// `pressure` 7.2 holds what the folds read in vowels, 7.1-7.2 cmH₂O, once the lungs' port stopped taking
/// its 0.8 (hill-climb log, experiment 30).
pub const DEFAULT_SOURCE: VoiceSource = VoiceSource {
    f0: 110.0,
    glide: 0.06,
    pressure: 7.2,
    breathiness: 0.15,
    tension: 0.5,
    fry: 0.0,
    roughness: 0.1,
    vibrato_depth: 0.0,
    vibrato_rate: 6.0,
    drift: 5.0,
    voiced: true,
    brightness: 0.25,
    glottis_model: 0,
    loss_model: 0,
    fricative_model: 0,
    resonance_tuning: 0,
    tract_scale: 1.0,
    pharynx_warp: 1.0,
    belt: 0.0,
    growl: 0.0,
    throat_mic: 0.0,
    syrinx_interval: 0.0,
    talkbox: 0.0,
    growl_mode: 0,
    asymmetry: 0.0,
    overtone_focus: 0.0,
    atmosphere: 0.0,
    wall_material: 0,
    ingressive: 0,
    voice_dna: 0.0,
    shadow_puppet: 0.0,
};

/// Vocal effort from the lung pressure (cmH₂O). The folds read 0.8 less than the lungs while the
/// lungs' port took its share, so `(lungs − 3)/10` was this law on the same folds' pressure. The port's fix
/// moves neither the folds' pressure nor their effort (hill-climb log, experiment 32).
fn effort_at(pressure: f64) -> f64 {
    clamp((pressure.abs() - 2.2) / 10.0, 0.0, 1.0)
}

/// `Partial<VoiceSource>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SourcePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub f0: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glide: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressure: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breathiness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tension: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fry: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vibrato_depth: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vibrato_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drift: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voiced: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glottis_model: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loss_model: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fricative_model: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resonance_tuning: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tract_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pharynx_warp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub belt: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub growl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub throat_mic: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub syrinx_interval: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub talkbox: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub growl_mode: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asymmetry: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overtone_focus: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atmosphere: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall_material: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ingressive: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_dna: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow_puppet: Option<f64>,
}

impl SourcePatch {
    pub fn f0(f0: f64) -> Self {
        SourcePatch { f0: Some(f0), ..Default::default() }
    }
    /// `Object.assign(source, patch)`
    pub fn apply(&self, s: &mut VoiceSource) {
        macro_rules! set {
            ($($f:ident),*) => { $( if let Some(x) = self.$f { s.$f = x; } )* };
        }
        set!(f0, glide, pressure, breathiness, tension, fry, roughness, vibrato_depth, vibrato_rate, drift, voiced, brightness, glottis_model, loss_model, fricative_model, resonance_tuning, tract_scale, pharynx_warp, belt, growl, throat_mic, syrinx_interval, talkbox, growl_mode, asymmetry, overtone_focus, atmosphere, wall_material, ingressive, voice_dna, shadow_puppet);
    }
    pub fn merge(&mut self, o: &SourcePatch) {
        macro_rules! set {
            ($($f:ident),*) => { $( if o.$f.is_some() { self.$f = o.$f; } )* };
        }
        set!(f0, glide, pressure, breathiness, tension, fry, roughness, vibrato_depth, vibrato_rate, drift, voiced, brightness, glottis_model, loss_model, fricative_model, resonance_tuning, tract_scale, pharynx_warp, belt, growl, throat_mic, syrinx_interval, talkbox, growl_mode, asymmetry, overtone_focus, atmosphere, wall_material, ingressive, voice_dna, shadow_puppet);
    }
    pub fn from_source(s: &VoiceSource) -> Self {
        SourcePatch {
            f0: Some(s.f0),
            glide: Some(s.glide),
            pressure: Some(s.pressure),
            breathiness: Some(s.breathiness),
            tension: Some(s.tension),
            fry: Some(s.fry),
            roughness: Some(s.roughness),
            vibrato_depth: Some(s.vibrato_depth),
            vibrato_rate: Some(s.vibrato_rate),
            drift: Some(s.drift),
            voiced: Some(s.voiced),
            brightness: Some(s.brightness),
            glottis_model: Some(s.glottis_model),
            loss_model: Some(s.loss_model),
            fricative_model: Some(s.fricative_model),
            resonance_tuning: Some(s.resonance_tuning),
            tract_scale: Some(s.tract_scale),
            pharynx_warp: Some(s.pharynx_warp),
            belt: Some(s.belt),
            growl: Some(s.growl),
            throat_mic: Some(s.throat_mic),
            syrinx_interval: Some(s.syrinx_interval),
            talkbox: Some(s.talkbox),
            growl_mode: Some(s.growl_mode),
            asymmetry: Some(s.asymmetry),
            overtone_focus: Some(s.overtone_focus),
            atmosphere: Some(s.atmosphere),
            wall_material: Some(s.wall_material),
            ingressive: Some(s.ingressive),
            voice_dna: Some(s.voice_dna),
            shadow_puppet: Some(s.shadow_puppet),
        }
    }
}

pub const SCOPE_POINTS: usize = 256;
const SCOPE_LEN: usize = 4096;

/// Scalars at the head of the flat telemetry block, in order: phLen, orLen, velumPort, f0, voicing,
/// pLung, outRms, noiseLevel, noiseNode, gate, clock, then the array lengths nArtic, nPh, nOr,
/// nScope, nActive. The arrays follow: artic, phAreas, orAreas, pressureRms (nPh+nOr),
/// flow (nPh+nOr), glottalArea (nScope), glottalFlow (nScope).
pub const TELE_HEADER: usize = 16;
/// Size of the active-label area: up to 4 × (length byte, 24 bytes).
pub const TELE_LABELS: usize = 4 * 25;

/// Fixed-size telemetry snapshot (~60 Hz) for visuals. Buffers are reused between snapshots.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTelemetry {
    pub artic: Vec<f32>,
    pub ph_areas: Vec<f32>,
    pub or_areas: Vec<f32>,
    pub ph_len: f64,
    pub or_len: f64,
    pub pressure_rms: Vec<f32>,
    pub flow: Vec<f32>,
    pub velum_port: f64,
    pub glottal_area: Vec<f32>,
    pub glottal_flow: Vec<f32>,
    pub f0: f64,
    pub voicing: f64,
    pub p_lung: f64,
    pub out_rms: f64,
    pub noise_level: f64,
    pub noise_node: i32,
    pub gate: f64,
    /// voice clock (s) for score playheads
    pub clock: f64,
    /// labels of gestures active now (at most 4)
    pub active: Vec<Label>,
}

impl VoiceTelemetry {
    /// The snapshot as one flat block (see [`TELE_HEADER`]) and its active labels. Allocates only
    /// if `block` lacks the capacity.
    pub fn write_flat(&self, block: &mut Vec<f64>, labels: &mut [u8]) {
        let t = self;
        block.clear();
        block.extend_from_slice(&[t.ph_len, t.or_len, t.velum_port, t.f0, t.voicing, t.p_lung, t.out_rms, t.noise_level, t.noise_node as f64, t.gate, t.clock]);
        block.extend_from_slice(&[t.artic.len() as f64, t.ph_areas.len() as f64, t.or_areas.len() as f64, t.glottal_area.len() as f64, t.active.len() as f64]);
        debug_assert_eq!(block.len(), TELE_HEADER);
        for arr in [&t.artic, &t.ph_areas, &t.or_areas, &t.pressure_rms, &t.flow, &t.glottal_area, &t.glottal_flow] {
            block.extend(arr.iter().map(|x| *x as f64));
        }
        for (i, l) in t.active.iter().enumerate() {
            let bytes = l.as_bytes();
            labels[i * 25] = bytes.len() as u8;
            labels[i * 25 + 1..i * 25 + 1 + bytes.len()].copy_from_slice(bytes);
        }
    }

    /// Room for every array at `n_tract` tube sections, so later snapshots of up to that size don't
    /// allocate. `block` is the flat block for [`VoiceTelemetry::write_flat`].
    pub fn reserve(&mut self, n_tract: usize, block: &mut Vec<f64>) {
        fn room<T>(v: &mut Vec<T>, n: usize) {
            v.reserve(n.saturating_sub(v.len()));
        }
        room(&mut self.artic, N_ARTIC);
        room(&mut self.ph_areas, n_tract);
        room(&mut self.or_areas, n_tract);
        room(&mut self.pressure_rms, n_tract);
        room(&mut self.flow, n_tract);
        room(&mut self.glottal_area, SCOPE_POINTS);
        room(&mut self.glottal_flow, SCOPE_POINTS);
        room(&mut self.active, 4);
        room(block, TELE_HEADER + N_ARTIC + 4 * n_tract + 2 * SCOPE_POINTS);
    }
}

#[derive(Clone, Debug)]
pub struct HumanVoice {
    pub fs_out: f64,
    pub m: usize,
    pub fs: f64,
    pub airway: HumanAirway,
    pub glottis: crate::sources::glottis::ParametricGlottis,
    pub two_mass: TwoMassGlottis,
    pub syrinx_l: SyrinxLabia,
    pub syrinx_r: SyrinxLabia,
    pub brass_reed: LipReed,
    pub ventricular: VentricularValve,
    pub wakita: WakitaFollower,
    pub artic: ArticulatorBank,
    pub source: VoiceSource,
    /// Rothenberg (1968) active supraglottal cavity expansion state (0..1) during voiced obstruents
    pub obstruent_exp: f64,
    dna_tremor_phase: f64,
    // Talkbox compression-driver & PolyBLEP fallback state
    tb_phase: f64,
    tb_horn_lp: f64,
    tb_horn_coef: f64,
    tb_sc_env: f64,
    tb_prev_in: f64,
    dec: Decimator,
    /// true for non-primary ensemble throats (skips UI scope/RMS telemetry & runs 2D spline geometry at ~300 Hz)
    pub auxiliary: bool,
    /// internal samples per control step
    ctrl_every: usize,
    ctrl_counter: i64,
    /// breath gate 0..1 (note on/off)
    pub gate: f64,
    gate_target: f64,
    /// time left (s) during which a release of the gate follows the score's own breath ramp
    score_breath_hold: f64,
    p_lung: f64,
    /// lung pressure applied this sample, ramped toward `p_lung` across the control block
    p_lung_now: f64,
    p_lung_step: f64,
    /// the lung port's flow below its corner (cm³/s)
    lung_flow: f64,
    f0: f64,
    pub output_gain: f64,
    dc_x: f64,
    dc_y: f64,
    dc_coef: f64,
    // telemetry accumulators
    rms_acc: Vec<f64>,
    rms_count: u32,
    flow_sm: Vec<f64>,
    scope_area: Vec<f32>,
    scope_flow: Vec<f32>,
    scope_pos: usize,
    cycle_starts: [usize; 8],
    cycle_idx: usize,
    last_phase: f64,
    out_acc: f64,
    out_count: u32,
    sub: u32,
    /// gestural score and voice clock (s)
    pub score: GestureScore,
    pub clock: f64,
    blend: [Blended; N_CONTROL],
    base_abduction: f64,
    base_closure: f64,
    score_f0: Option<f64>,
    lim_env: f64,
    lim_hold: i64,
    lim_hold_n: i64,
    lim_release: f64,
    /// tissue may compress this far (cm) before the palate stops the articulator
    pub max_penetration: f64,
    /// pitch bend (ratio), on top of whatever sets the pitch
    pub bend: f64,
}

/// How many times the airway is oversampled at this output rate: the smallest factor that puts
/// the simulation above 60 kHz (2× at 44.1 and 48 kHz, 1× at 88.2 and 96 kHz). The tubes keep a
/// minimum section count, so a lower simulation rate makes the sections shorter than one step of
/// sound and the airway blows up: at 2× a 16 kHz output (a Bluetooth headset's) went NaN within a
/// second, and 24 kHz ran at the limiter ceiling (issue #33).
pub fn oversample_for(fs_out: f64) -> usize {
    js_max(1.0, (60000.0 / fs_out).floor() + 1.0) as usize
}

impl HumanVoice {
    /// A voice rendering at `fs_out`, simulating at `fs_out · oversample`.
    pub fn new(fs_out: f64, body: HumanBody, oversample: usize) -> Self {
        let m = oversample;
        let fs = fs_out * m as f64;
        let airway = HumanAirway::new(fs, body);
        let n_tract = airway.n_ph + airway.n_or;
        let mut v = HumanVoice {
            fs_out,
            m,
            fs,
            airway,
            glottis: crate::sources::glottis::ParametricGlottis::new(fs),
            two_mass: TwoMassGlottis::new(fs, body.fold_length, body.scale),
            syrinx_l: SyrinxLabia::new(fs, 0.0),
            syrinx_r: SyrinxLabia::new(fs, 1.0),
            brass_reed: LipReed::new(fs),
            ventricular: VentricularValve::new(fs, body.fold_length, body.scale),
            wakita: WakitaFollower::new(fs_out),
            artic: ArticulatorBank::new(),
            source: DEFAULT_SOURCE,
            obstruent_exp: 0.0,
            dna_tremor_phase: 0.0,
            tb_phase: 0.0,
            tb_horn_lp: 0.0,
            tb_horn_coef: 1.0 - exp((-2.0 * PI * 1150.0) / fs),
            tb_sc_env: 0.0,
            tb_prev_in: 0.0,
            dec: Decimator::new(m),
            auxiliary: false,
            ctrl_every: 64 * m,
            ctrl_counter: 0,
            gate: 0.0,
            gate_target: 0.0,
            score_breath_hold: 0.0,
            p_lung: 0.0,
            p_lung_now: 0.0,
            p_lung_step: 0.0,
            lung_flow: 0.0,
            f0: DEFAULT_SOURCE.f0,
            output_gain: 5.5e-7,
            dc_x: 0.0,
            dc_y: 0.0,
            dc_coef: exp((-2.0 * PI * 25.0) / fs_out),
            rms_acc: vec![0.0; n_tract],
            rms_count: 0,
            flow_sm: vec![0.0; n_tract],
            scope_area: vec![0.0; SCOPE_LEN],
            scope_flow: vec![0.0; SCOPE_LEN],
            scope_pos: 0,
            cycle_starts: [0; 8],
            cycle_idx: 0,
            last_phase: 0.0,
            out_acc: 0.0,
            out_count: 0,
            sub: 0,
            score: GestureScore::new(),
            clock: 0.0,
            blend: [Blended::default(); N_CONTROL],
            base_abduction: 0.0,
            base_closure: 0.0,
            score_f0: None,
            lim_env: 0.0,
            lim_hold: 0,
            lim_hold_n: crate::math::js_round(0.025 * fs_out) as i64,
            lim_release: exp(-1.0 / (0.2 * fs_out)),
            max_penetration: 0.1,
            bend: 1.0,
        };
        let x = v.artic.x;
        v.airway.apply(&x, 0.0);
        v.airway.net.snap_to_targets();
        // a level match: at their higher f0 smaller bodies radiate more for the same flow, since the
        // output is the flow's derivative (a ramp from the adult female's scale up to the adult
        // male's, so blended bodies have no step)
        let sc = v.airway.body.scale;
        v.output_gain *= if sc >= 1.0 {
            1.0
        } else if sc <= 0.9 {
            0.875
        } else {
            0.875 + 0.125 * (sc - 0.9) / 0.1
        };
        v.apply_source();
        v
    }

    /// The defaults the browser uses: male body, oversampled by [`oversample_for`].
    pub fn with_defaults(fs_out: f64) -> Self {
        Self::new(fs_out, BODY_MALE, oversample_for(fs_out))
    }

    pub fn set_articulation(&mut self, values: &ArticPatch, tip_free: Option<bool>) {
        if let Some(t) = tip_free {
            self.artic.tip_free = t;
        }
        self.artic.set_target(values);
    }

    pub fn set_source(&mut self, values: &SourcePatch) {
        values.apply(&mut self.source);
        self.apply_source();
    }

    /// Add gestures (times on the voice clock).
    pub fn schedule(&mut self, gestures: &[Gesture]) {
        self.score.add_all(gestures);
    }

    /// End the open-ended gestures with this tag now (a sung note's key was released).
    pub fn release(&mut self, tag: f64) {
        self.score.release(tag, self.clock);
    }

    /// Cancel scheduled gestures (speech stops; the voice returns to the performer's posture).
    pub fn cancel_score(&mut self) {
        self.score.clear();
    }

    /// breath/voice on (1) or off (0); intermediate values scale the pressure
    pub fn set_gate(&mut self, level: f64) {
        self.gate_target = clamp(level, 0.0, 1.5);
    }

    /// Reseed biological PRNGs and slow drift so multi-throat ensembles never comb-filter.
    pub fn reseed(&mut self, seed: u32) {
        self.glottis.reseed(seed);
        self.two_mass.reseed(seed);
        self.ventricular.reseed(seed);
        self.airway.net.reseed(seed);
    }

    /// Configure as an auxiliary ensemble throat (Doubler / SATB Choir): skips unused UI scope/RMS
    /// buffers and updates 2D midsagittal spline geometry at ~300 Hz (with sub-stepped articulator ODEs
    /// and per-sample linear area ramps in `AirwayNetwork::step`), keeping 4-voice 96 kHz polyphony real-time.
    pub fn set_auxiliary(&mut self, aux: bool) {
        self.auxiliary = aux;
        self.ctrl_every = if aux {
            ((self.fs / 300.0).round() as usize).max(64 * self.m)
        } else {
            64 * self.m
        };
    }

    fn apply_source(&mut self) {
        let s = self.source;
        let sygyt = clamp(s.overtone_focus, 0.0, 1.0);
        self.airway.sygyt_sublingual = sygyt;
        self.airway.set_physics_models(
            LossModel::from_u8(s.loss_model),
            FricativeModel::from_u8(s.fricative_model),
            ResonanceTuning::from_u8(s.resonance_tuning),
        );
        let dna = clamp(s.voice_dna, -1.0, 1.0);
        let ts_eff = s.tract_scale * (1.0 + 0.24 * dna);
        let pw_eff = s.pharynx_warp * (1.0 + 0.18 * dna);
        self.airway.set_warp_and_belt(ts_eff, pw_eff, s.belt);
        let growl_amt = clamp(s.growl, 0.0, 1.0);
        let growl_mode = GrowlMode::from_u8(s.growl_mode);
        self.ventricular.growl = growl_amt;
        self.ventricular.mode = growl_mode;
        self.airway.growl_epilarynx = if growl_amt > 1e-6 && (growl_mode == GrowlMode::Aryepiglottic || growl_mode == GrowlMode::FryScream) {
            growl_amt
        } else {
            0.0
        };

        let atmo = clamp(s.atmosphere, -1.0, 1.0);
        if atmo < -1e-6 {
            let a = -atmo;
            self.airway.net.gas_rho_scale = 1.0 + 3.2 * a;
            self.airway.net.gas_c_scale = 1.0 - 0.50 * a;
            self.airway.gas_len_scale = 1.0;
            self.airway.net.rad_inertance_scale = 1.0;
        } else if atmo > 1e-6 {
            let a = atmo;
            self.airway.net.gas_rho_scale = 1.0 - 0.64 * a;
            self.airway.net.gas_c_scale = 1.0;
            self.airway.gas_len_scale = 1.0 / (1.0 + 0.65 * a);
            self.airway.net.rad_inertance_scale = 1.0 / (1.0 + 0.55 * a);
        } else {
            self.airway.net.gas_rho_scale = 1.0;
            self.airway.net.gas_c_scale = 1.0;
            self.airway.gas_len_scale = 1.0;
            self.airway.net.rad_inertance_scale = 1.0;
        }
        self.airway.net.set_wall_material(WallMaterial::from_u8(s.wall_material));
        self.airway.net.nonlinear_shock = if growl_amt > 1e-6 && growl_mode == GrowlMode::FryScream { 0.85 * growl_amt } else { 0.0 };
        self.airway.net.viscous_scale = if sygyt > 1e-6 { 1.0 - 0.55 * sygyt } else { 1.0 };

        let g = &mut self.glottis.params;
        g.model = GlottisModel::from_u8(s.glottis_model);
        g.asymmetry = clamp(
            s.asymmetry
                + 0.28 * js_max(0.0, dna)
                + if growl_amt > 1e-6 && growl_mode == GrowlMode::Bifurcation { 0.65 * growl_amt } else { 0.0 },
            0.0,
            1.0,
        );
        g.ingressive = s.ingressive > 0;
        let k2 = self.airway.body.scale * self.airway.body.scale;
        // the pulse's peak area is the vibrating fold's length by how far its edge swings
        let body = self.airway.body;
        g.amplitude = 0.17 * body.fold_length * body.scale * (if s.voiced { 1.0 } else { 0.0 });
        // A source change in the middle of a scored note keeps what the score has put on the
        // abduction, the vibrato and the effort (the control step sets them again): dropping them
        // until that step made a stream of changes (aftertouch) crackle.
        let scored = g.abduction - self.base_abduction;
        self.base_abduction = (if s.voiced { 0.1 * s.breathiness * s.breathiness } else { 0.2 + 0.1 * s.breathiness }) * k2;
        g.abduction = self.base_abduction + scored;
        self.base_closure = 0.0;
        // Most voices, women's and trained singers' included, leave a small posterior gap between
        // the arytenoids through the closed phase (Södersten & Lindestad 1990). It leaks a little
        // air and damps the tract, which lifts H1 and the band below 500 Hz.
        let dna_chink = if dna > 0.0 { 0.014 * dna } else { 0.0 };
        g.chink = (0.008 + 0.03 * s.breathiness + dna_chink) * k2;
        g.open_quotient = 0.78 - 0.36 * s.tension + body.open_phase - 0.08 * dna;
        // Zhang 2016 (JASA 139, 1493, table II): closed quotient −0.0247 per degree of resting angle, in a 3D
        // model whose 0-4° open 0-10.1 mm². It's secondary there to the folds' thickness (hill-climb log, experiment 32)
        g.open_with_abduction = 0.98;
        // The folds close along their length and depth over a return phase, not all at once, so
        // a sung or spoken voice closes softly (0.22 at tension 0.55): an abrupt closure put
        // 3-8 dB too much energy above 2 kHz. Pressing harder than that brings the abrupt closure
        // back, up to 0.95 at full tension, so a pressed voice still has its edge. Brightness moves
        // the closure from there, and shortens or lengthens the closing phase: 0 closes as softly as
        // the model allows, 1 about as abruptly as a pressed voice.
        let bright = s.brightness - DEFAULT_SOURCE.brightness;
        let belt = clamp(s.belt, 0.0, 1.0);
        let scrm = if growl_amt > 1e-6 && growl_mode == GrowlMode::FryScream { 0.45 * growl_amt } else { 0.0 };
        let by_tension = 0.4 * s.tension + 1.375 * js_max(0.0, s.tension - 0.6);
        g.closure_sharpness = clamp(by_tension + 0.8 * bright + 0.28 * belt + scrm, 0.0, 1.0);
        g.skew = 0.56 + 0.16 * s.tension + 0.2 * bright + 0.08 * belt + 0.15 * scrm;
        g.fry = clamp(s.fry + scrm, 0.0, 1.0);
        // Jitter of a healthy, trained voice at the default roughness (0.1): about 0.45 %, well
        // under the clinical threshold (MDVP: 1.04 %).
        g.jitter = 0.0021 + 0.0245 * s.roughness;
        g.shimmer = 0.02 + 0.22 * s.roughness;
        g.diplophonia = if s.roughness > 0.5 { (s.roughness - 0.5) * 1.4 } else { 0.0 };
        g.vibrato_rate = s.vibrato_rate;
        g.drift = s.drift;
        // while a score runs, the control step sets these: the score's vibrato, and the effort from
        // the breath the gate lets through
        if self.score.size() == 0 {
            g.vibrato_depth = s.vibrato_depth;
            g.effort = effort_at(s.pressure);
        }
        self.two_mass.params = self.glottis.params;
    }

    /// Render `out.len()` output samples.
    pub fn render(&mut self, out: &mut [f32]) {
        self.render_with_carrier(out, None);
    }

    /// Render `out.len()` output samples, optionally injecting an external audio carrier (`carrier`)
    /// into the 1973 Heil Talk Box oropharyngeal hose port when `source.talkbox > 0`.
    pub fn render_with_carrier(&mut self, out: &mut [f32], carrier: Option<&[f32]>) {
        let m = self.m;
        let inv_m = 1.0 / m as f64;
        let lungs = self.airway.lungs;
        let (lung_port, lung_excess, lung_coef) = (self.airway.lung_port, self.airway.lung_port_excess, self.airway.lung_port_coef);
        let sub_node = self.airway.trachea.last_node();
        let supra = self.airway.pharynx.first_node();
        let ary_branch = self.airway.branch_of(self.airway.pharynx, 1);
        let hose_node = self.airway.pharynx.node(1.min(self.airway.n_ph.saturating_sub(1)));
        let gp = self.airway.glottis_port;
        let n_ph = self.airway.n_ph;
        let n_or = self.airway.n_or;
        let ph_first = self.airway.pharynx.first_node();
        let or_first = self.airway.oral.first_node();
        let k_scale = self.airway.body.scale;
        let k2 = k_scale * k_scale;
        for (idx, o) in out.iter_mut().enumerate() {
            let sc_target = carrier.and_then(|c| c.get(idx)).copied().unwrap_or(0.0) as f64;
            if self.source.shadow_puppet > 1e-6 {
                self.wakita.push_sample(sc_target);
            }
            let sc_prev = self.tb_prev_in;
            self.tb_prev_in = sc_target;
            let sc_abs = sc_target.abs();
            if sc_abs > self.tb_sc_env {
                self.tb_sc_env += 0.08 * (sc_abs - self.tb_sc_env);
            } else {
                self.tb_sc_env *= 0.9992;
            }
            for sub_i in 0..m {
                if self.ctrl_counter <= 0 {
                    self.control();
                }
                self.ctrl_counter -= 1;
                let net = &mut self.airway.net;
                self.p_lung_now += self.p_lung_step;
                // the port's resistance is for sound: below its corner the lungs give back what it
                // takes beyond the lower airways' own, a passive R_dc + R·s/(s + ωc)
                self.lung_flow += lung_coef * (net.u[lung_port] - self.lung_flow);
                let tb_mix = clamp(self.source.talkbox, 0.0, 1.0);
                let lung_scale = if tb_mix > 1e-6 { 1.0 - 0.65 * tb_mix } else { 1.0 };
                net.set_fixed_pressure(lungs, (self.p_lung_now + lung_excess * self.lung_flow) * lung_scale);
                let growl_on = self.ventricular.growl > 1e-6;
                let p_down = if growl_on { self.ventricular.p_intra } else { net.p[supra] };
                let dp_g = net.p[sub_node] - p_down;
                let g_model = GlottisModel::from_u8(self.source.glottis_model);
                let mut a_raw = match g_model {
                    GlottisModel::TwoMass => {
                        let area = self.two_mass.next(net.p[sub_node], p_down);
                        self.glottis.f0_now = self.two_mass.f0_now;
                        self.glottis.voicing = self.two_mass.voicing;
                        self.glottis.area = area;
                        self.glottis.set_cycle_phase(self.two_mass.cycle_phase());
                        area
                    }
                    GlottisModel::Syrinx => {
                        let _ = self.glottis.next(dp_g);
                        let f0 = clamp(self.glottis.f0_now, 35.0, 4000.0);
                        let iv = clamp(self.source.syrinx_interval, -12.0, 12.0);
                        self.syrinx_l.f0 = f0;
                        self.syrinx_r.f0 = clamp(f0 * pow(2.0, iv / 12.0), 35.0, 6000.0);
                        let drv = clamp(0.18 + 0.62 * self.glottis.params.effort + 0.25 * (self.source.brightness - 0.25), 0.05, 1.0);
                        let ten = clamp(self.source.tension, 0.05, 0.98);
                        self.syrinx_l.drive = drv;
                        self.syrinx_r.drive = drv;
                        self.syrinx_l.tension = ten;
                        self.syrinx_r.tension = ten;
                        self.syrinx_l.gate = 1.0;
                        self.syrinx_r.gate = 1.0;
                        let ol = self.syrinx_l.next();
                        let or_ = self.syrinx_r.next();
                        let w_r = if iv.abs() < 0.02 { 0.22 } else { 0.48 };
                        let open = (1.0 - w_r) * ol + w_r * or_;
                        let area = js_max(0.0, 1.25 * self.glottis.vibratory_scale() * open + self.glottis.static_area());
                        self.glottis.area = area;
                        area
                    }
                    GlottisModel::BrassReed => {
                        let _ = self.glottis.next(dp_g);
                        let ten = clamp(self.source.tension, 0.0, 1.0);
                        let f_reed = clamp(self.glottis.f0_now * 0.88, 32.0, 1800.0);
                        self.brass_reed.f = f_reed;
                        self.brass_reed.zeta = 0.065 + 0.09 * (1.0 - ten);
                        self.brass_reed.width = 1.25 * k_scale;
                        self.brass_reed.h0 = 0.003 * k_scale;
                        let f_scale = clamp((f_reed / 180.0) * (f_reed / 180.0), 0.35, 14.0);
                        self.brass_reed.surface_per_mass = (34.0 * f_scale) / k_scale;
                        let reed_open = clamp(self.brass_reed.next(dp_g), 0.0, 0.55 * k2);
                        let area = js_max(0.0, reed_open * self.glottis.voicing + self.glottis.static_area());
                        self.glottis.area = area;
                        area
                    }
                    GlottisModel::Stock | GlottisModel::FantLf => self.glottis.next(dp_g),
                };
                if tb_mix > 1e-6 {
                    let stat = self.glottis.static_area();
                    a_raw = stat + (a_raw - stat) * (1.0 - 0.94 * tb_mix);
                    // Linearly interpolate external sidechain sample across oversampled substeps;
                    // when no sidechain audio is patched in (`tb_sc_env < 4e-4`), generate a band-limited
                    // PolyBLEP sawtooth carrier at `f0_now` gated by breath so Talkbox plays standalone too.
                    let frac = (sub_i + 1) as f64 * inv_m;
                    let ext_sig = sc_prev + (sc_target - sc_prev) * frac;
                    let dt_phase = clamp(self.glottis.f0_now / self.fs, 1e-5, 0.45);
                    self.tb_phase += dt_phase;
                    if self.tb_phase >= 1.0 {
                        self.tb_phase -= 1.0;
                    }
                    let p = self.tb_phase;
                    let mut saw = 2.0 * p - 1.0;
                    if p < dt_phase {
                        let t_b = p / dt_phase;
                        saw -= t_b + t_b - t_b * t_b - 1.0;
                    } else if p > 1.0 - dt_phase {
                        let t_b = (p - 1.0) / dt_phase;
                        saw -= t_b * t_b + t_b + t_b + 1.0;
                    }
                    let sc_blend = clamp((self.tb_sc_env - 2e-4) / 1.5e-3, 0.0, 1.0);
                    let gate_env = clamp(self.gate.abs(), 0.0, 1.2);
                    // When external sidechain is active, let articulatory movement or breath pass it
                    // even if vocal cords are whispered (`voiced = false`), or gate gently when idle.
                    let carrier_raw = sc_blend * ext_sig * (0.25 + 0.75 * js_max(gate_env, if self.score.size() > 0 { 1.0 } else { 0.0 }))
                        + (1.0 - sc_blend) * saw * gate_env * 0.55;
                    self.tb_horn_lp += self.tb_horn_coef * (carrier_raw - self.tb_horn_lp);
                    let horn_u = (0.72 * self.tb_horn_lp + 0.28 * carrier_raw) * 320.0 * k2 * tb_mix;
                    net.ext_flow[hose_node] += horn_u;
                    if sc_blend > 0.2 && ext_sig.abs() > 1e-3 {
                        self.glottis.voicing = js_max(self.glottis.voicing, tb_mix * 0.85);
                    }
                }
                let a = if growl_on {
                    let (eff, supra_psrc) = self.ventricular.step(a_raw, net.p[sub_node], net.p[supra], net.u[gp], self.glottis.f0_now, net.gas_rho_scale);
                    net.psrc[ary_branch] += supra_psrc;
                    self.glottis.area = eff;
                    eff
                } else {
                    a_raw
                };
                net.set_port_area(gp, a);
                let raw_y = net.step();
                let y = if self.source.throat_mic > 1e-6 {
                    raw_y + clamp(self.source.throat_mic, 0.0, 1.0) * 2.8 * net.out_wall
                } else {
                    raw_y
                };
                if self.dec.push(y) {
                    // output sample
                    let mut v = self.dec.value * self.output_gain;
                    // DC blocker
                    let hp = v - self.dc_x + self.dc_coef * self.dc_y;
                    self.dc_x = v;
                    self.dc_y = hp;
                    v = hp;
                    // output limiter: a peak envelope held for longer than a glottal period, so a loud
                    // sung vowel is turned down by a steady gain instead of being squared off; only a
                    // rising level touches the soft clip
                    let av = v.abs();
                    if av >= self.lim_env {
                        self.lim_env = av;
                        self.lim_hold = self.lim_hold_n;
                    } else if self.lim_hold > 0 {
                        self.lim_hold -= 1;
                    } else {
                        self.lim_env *= self.lim_release;
                    }
                    if self.lim_env > 0.75 {
                        v *= 0.75 / self.lim_env;
                    }
                    let al = v.abs();
                    if al > 0.85 {
                        v = js_sign(v) * (0.85 + 0.15 * tanh((al - 0.85) / 0.15));
                    }
                    *o = v as f32;
                    self.out_acc += v * v;
                    self.out_count += 1;
                    if !self.auxiliary {
                        // glottal scope at output rate
                        self.scope_area[self.scope_pos] = a as f32;
                        self.scope_flow[self.scope_pos] = net.u[gp] as f32;
                        let ph = self.glottis.cycle_phase();
                        if ph < self.last_phase {
                            self.cycle_starts[self.cycle_idx & 7] = self.scope_pos;
                            self.cycle_idx += 1;
                        }
                        self.last_phase = ph;
                        self.scope_pos = (self.scope_pos + 1) % SCOPE_LEN;
                    }
                }
                if !self.auxiliary {
                    // decimated RMS accumulation for the pressure visualisation
                    self.sub = self.sub.wrapping_add(1);
                    if self.sub & 3 == 0 {
                        let p = &self.airway.net.p;
                        for k in 0..n_ph {
                            let v = p[ph_first + k];
                            self.rms_acc[k] += v * v;
                        }
                        for k in 0..n_or {
                            let v = p[or_first + k];
                            self.rms_acc[n_ph + k] += v * v;
                        }
                        self.rms_count += 1;
                    }
                }
            }
        }
    }

    /// Control-rate update: articulator dynamics, geometry → areas, breath, pitch.
    fn control(&mut self) {
        let dt = self.ctrl_every as f64 / self.fs;
        let t = self.clock;
        let mut breath_act = 0.0;
        let mut breath_val = 0.0;
        let mut f0_target = self.source.f0;
        if self.score.size() > 0 {
            self.score.blend_all(t, &mut self.blend);
            let b = &self.blend;
            // performer's base posture keeps a small say on keys the score controls
            if self.auxiliary && dt > 0.002 {
                self.artic.step(0.5 * dt, Some(&b[..]), 0.05);
                self.artic.step(0.5 * dt, Some(&b[..]), 0.05);
            } else {
                self.artic.step(dt, Some(&b[..]), 0.05);
            }
            let gp = &mut self.glottis.params;
            let k2 = self.airway.body.scale * self.airway.body.scale;
            let ab = b[ControlKey::ABDUCTION.index()];
            let ab_act = if ab.weight > 0.0 { js_min(1.0, ab.weight / 2.0) } else { 0.0 };
            gp.abduction = self.base_abduction + ab.value * ab_act * k2;
            let cl = b[ControlKey::CLOSURE.index()];
            gp.closure = js_max(self.base_closure, if cl.weight > 0.0 { cl.value * js_min(1.0, cl.weight / 2.0) } else { 0.0 });
            let br = b[ControlKey::BREATH.index()];
            if br.weight > 0.0 {
                breath_act = js_min(1.0, br.weight);
                breath_val = br.value;
            }
            let vb = b[ControlKey::VIBRATO.index()];
            gp.vibrato_depth = if vb.weight > 0.0 { (self.source.vibrato_depth * 0.05 + vb.value * vb.weight) / (0.05 + vb.weight) } else { self.source.vibrato_depth };
            let pf = b[ControlKey::F0.index()];
            if pf.weight > 0.0 {
                f0_target = (self.source.f0 * 0.02 + pf.value * pf.weight) / (0.02 + pf.weight);
                self.score_f0 = Some(f0_target);
            } else {
                self.score_f0 = None;
            }
            if js_trunc_i32(self.clock * 10.0) != js_trunc_i32((self.clock - dt) * 10.0) {
                self.score.prune(t - 0.2);
            }
        } else {
            if self.auxiliary && dt > 0.002 {
                self.artic.step(0.5 * dt, None, 1.0);
                self.artic.step(0.5 * dt, None, 1.0);
            } else {
                self.artic.step(dt, None, 1.0);
            }
            self.glottis.params.abduction = self.base_abduction;
            self.glottis.params.closure = self.base_closure;
            self.score_f0 = None;
        }
        self.clock += dt;
        // Sundberg (1975) high-note resonance tuning & Haskins (1989) Task-Dynamics + Rothenberg (1968)
        // active supraglottal expansion during voiced obstruent closures.
        let res_mode = ResonanceTuning::from_u8(self.source.resonance_tuning);
        let sundberg = res_mode != ResonanceTuning::Off;
        let haskins = res_mode == ResonanceTuning::Haskins89;
        if haskins {
            let k2 = self.airway.body.scale * self.airway.body.scale;
            let min_or = self.airway.or_min.iter().copied().fold(f64::INFINITY, js_min);
            let vel_open = self.airway.frame.as_ref().map_or(0.0, |f| f.velum_port);
            let voiced_stop = self.source.voiced
                && self.gate > 0.15
                && min_or < 0.14 * k2
                && vel_open < 0.08 * k2
                && self.glottis.params.abduction < 0.09 * k2;
            let goal = if voiced_stop { 1.0 } else { 0.0 };
            let tau_exp = if goal > self.obstruent_exp { 0.016 } else { 0.035 };
            self.obstruent_exp += (goal - self.obstruent_exp) * (1.0 - exp(-dt / tau_exp));
            crate::airway::network::tiny(&mut self.obstruent_exp);
        } else {
            self.obstruent_exp = 0.0;
        }
        let obs_exp = self.obstruent_exp;
        let eff_tgt = self.artic.effective;
        let tip_free = self.artic.tip_free;
        let belt = clamp(self.source.belt, 0.0, 1.0);
        let belt_on = belt > 1e-6;
        let dna = clamp(self.source.voice_dna, -1.0, 1.0);
        let sygyt = clamp(self.source.overtone_focus, 0.0, 1.0);
        let puppet_mix = clamp(self.source.shadow_puppet, 0.0, 1.0);
        let puppet_pose = if puppet_mix > 1e-6 { self.wakita.solve(dt) } else { None };
        let tune_artic = |mut x: crate::anatomy::human::HumanArtic, f0: f64| -> crate::anatomy::human::HumanArtic {
            if dna.abs() > 1e-6 {
                x.larynx = clamp(x.larynx - 0.52 * dna, -1.6, 1.6);
            }
            if haskins {
                // Saltzman & Munhall (1989): inter-articulator jaw/lip & jaw/tongue constriction synergy
                if eff_tgt.lip_ap < 0.18 && eff_tgt.labiodental < 0.25 {
                    let jaw_lag = js_max(0.0, x.jaw - 0.35);
                    x.jaw = clamp(x.jaw - 0.32 * jaw_lag, -0.1, 2.6);
                    x.lip_ap = clamp(x.lip_ap - 0.38 * jaw_lag, -0.4, 2.4);
                } else if !tip_free && eff_tgt.tt_y > 8.2 {
                    let jaw_excess = js_max(0.0, x.jaw - 0.45);
                    x.jaw = clamp(x.jaw - 0.28 * jaw_excess, -0.1, 2.6);
                }
                // Rothenberg (1968): active tongue-root advancement + larynx lowering sustains
                // transglottal pressure Δp across voiced stop closures (the pre-burst voice bar).
                if obs_exp > 1e-6 {
                    x.root = clamp(x.root + 0.46 * obs_exp, -1.0, 1.0);
                    x.larynx = clamp(x.larynx - 0.42 * obs_exp, -1.6, 1.6);
                }
            }
            if sundberg && f0 > 240.0 {
                let u = clamp((f0 - 240.0) / 520.0, 0.0, 1.0);
                // Only open oral vowels/postures (leave consonant closures like /p, b, m, f/ intact)
                if x.lip_ap > 0.08 && x.labiodental < 0.25 {
                    x.jaw = js_max(x.jaw, 0.55 + 1.55 * u);
                    x.lip_ap = js_max(x.lip_ap, 0.35 + 1.00 * u);
                }
            }
            if belt_on {
                x.larynx = clamp(x.larynx + 0.55 * belt, -1.6, 1.6);
                x.epilarynx = clamp(x.epilarynx + 0.30 * belt, 0.0, 1.0);
                if x.lip_ap > 0.08 && x.labiodental < 0.25 {
                    x.jaw = js_max(x.jaw, 0.65 + 1.15 * belt);
                    x.lip_ap = js_max(x.lip_ap, 0.50 + 0.85 * belt);
                    x.lip_width = clamp(js_max(x.lip_width, 0.50 + 0.50 * belt), 0.0, 1.0);
                    x.lip_prot = clamp(x.lip_prot - 0.25 * belt, -0.2, 1.5);
                    x.tb_y = clamp(x.tb_y - 0.80 * belt, 4.8, 9.2);
                }
            }
            if sygyt > 1e-6 {
                // Tuvan Sygyt / Khoomei overtone laser lock: tongue tip seals behind alveolar ridge
                // while tongue-body arch sweeps merged F2/F3 onto harmonic 6*f0 .. 15*f0.
                let f_whistle = clamp(f0 * (6.0 + 9.0 * sygyt), 850.0, 3300.0);
                let h_norm = clamp((f_whistle - 850.0) / 2450.0, 0.0, 1.0);
                let tbx_tgt = 2.15 + 2.15 * h_norm;
                let tby_tgt = 7.20 + 1.00 * h_norm;
                x.tb_x += sygyt * (tbx_tgt - x.tb_x);
                x.tb_y += sygyt * (tby_tgt - x.tb_y);
                x.tt_x += sygyt * (6.32 - x.tt_x);
                x.tt_y += sygyt * (8.82 - x.tt_y);
                x.epilarynx = js_max(x.epilarynx, 0.78 * sygyt);
                x.lip_prot += sygyt * (0.55 - x.lip_prot);
                x.lip_width += sygyt * ((0.22 + 0.45 * sygyt) - x.lip_width);
            }
            if let Some(pp) = puppet_pose {
                let w = puppet_mix * pp.active;
                x.jaw += w * (pp.jaw - x.jaw);
                x.tb_x += w * (pp.tb_x - x.tb_x);
                x.tb_y += w * (pp.tb_y - x.tb_y);
                x.lip_ap += w * (pp.lip_ap - x.lip_ap);
                x.lip_width += w * (pp.lip_width - x.lip_width);
                x.tt_x += w * (pp.tt_x - x.tt_x);
                x.tt_y += w * (pp.tt_y - x.tt_y);
            }
            x
        };
        // contact constraint on the frame computed anyway; re-apply only if a correction was made
        let mut x = tune_artic(self.artic.x, self.f0);
        self.airway.apply(&x, dt);
        if self.enforce_contacts() {
            x = tune_artic(self.artic.x, self.f0);
            self.airway.reapply(&x);
        }
        if sundberg || belt_on || sygyt > 1e-6 || puppet_pose.is_some() {
            self.artic.effective = x;
        }
        self.airway.net.begin_block(self.ctrl_every);
        self.ctrl_counter = self.ctrl_every as i64;
        // breath: fast attack, slower release; a speaking score breathes on its own
        // a negative breath gesture (ingressive: inward K snares, gasps) overrides the performer's breath
        let score_breath = breath_val * breath_act;
        let puppet_gate = puppet_pose.map_or(0.0, |pp| puppet_mix * pp.active * pp.gate);
        if let Some(pp) = puppet_pose {
            let k2 = self.airway.body.scale * self.airway.body.scale;
            self.glottis.params.abduction = js_max(self.glottis.params.abduction, puppet_mix * pp.active * pp.abduction * k2);
        }
        let gate_goal = if score_breath < 0.0 { score_breath } else { js_max(js_max(self.gate_target, score_breath), puppet_gate) };
        // a score shapes its own breath ramps (beatbox hits end their breath abruptly, phrases end
        // into silence), including the moments just after its breath gesture has ended; the slow
        // release is for the performer's note-offs
        self.score_breath_hold = if breath_act > 0.0 { 0.15 } else { js_max(0.0, self.score_breath_hold - dt) };
        let tau = if gate_goal > self.gate {
            0.025
        } else if self.score_breath_hold > 0.0 {
            0.02
        } else {
            0.07
        };
        self.gate += (gate_goal - self.gate) * (1.0 - exp(-dt / tau));
        // a breath let go decays toward zero for ever, and a denormal lung pressure makes denormals
        // of the whole airway (see `AirwayNetwork::flush_tiny`): nothing is nothing
        crate::airway::network::tiny(&mut self.gate);
        self.glottis.flush_tiny();
        self.two_mass.flush_tiny();
        self.syrinx_l.flush_tiny();
        self.syrinx_r.flush_tiny();
        self.brass_reed.flush_tiny();
        self.ventricular.flush_tiny();
        self.wakita.flush_tiny();
        crate::airway::network::tiny(&mut self.obstruent_exp);
        crate::airway::network::tiny(&mut self.tb_horn_lp);
        crate::airway::network::tiny(&mut self.tb_sc_env);
        crate::airway::network::tiny(&mut self.tb_prev_in);
        crate::airway::network::tiny(&mut self.dc_x);
        crate::airway::network::tiny(&mut self.dc_y);
        crate::airway::network::tiny(&mut self.lim_env);
        crate::airway::network::tiny(&mut self.lung_flow);
        self.p_lung = if self.source.ingressive > 0 {
            -self.source.pressure.abs() * CM_H2O * self.gate.abs()
        } else {
            self.source.pressure * CM_H2O * self.gate
        };
        if self.p_lung == 0.0 {
            crate::airway::network::tiny(&mut self.p_lung_now);
        }
        self.p_lung_step = (self.p_lung - self.p_lung_now) / self.ctrl_every as f64;
        // vocal effort follows the pressure actually applied: a harder breath (a louder sung note)
        // gives wider, sharper-closing pulses, as in real phonation, not just more flow
        self.glottis.params.effort = effort_at(self.source.pressure * self.gate);
        // pitch glide + elder 4.4 Hz tremor from Voice DNA
        let g = js_max(0.002, if self.score_f0.is_some() { 0.03 } else { self.source.glide });
        self.f0 *= pow(f0_target * self.bend / self.f0, 1.0 - exp(-dt / g));
        let mut f0_out = self.f0;
        if dna > 0.05 {
            self.dna_tremor_phase += 4.4 * dt;
            if self.dna_tremor_phase >= 1.0 {
                self.dna_tremor_phase -= 1.0;
            }
            let cents = 24.0 * dna * sin(2.0 * PI * self.dna_tremor_phase);
            f0_out *= pow(2.0, cents / 1200.0);
        }
        self.glottis.params.f0 = f0_out;
        self.two_mass.params = self.glottis.params;
        // smoothed mean flow per tract node (for particle speeds)
        if !self.auxiliary {
            let a = 1.0 - exp(-dt / 0.03);
            let n_ph = self.airway.n_ph;
            for k in 0..n_ph + self.airway.n_or {
                let br = if k < n_ph { self.airway.branch_of(self.airway.pharynx, k as isize) } else { self.airway.branch_of(self.airway.oral, (k - n_ph) as isize) };
                self.flow_sm[k] += a * (self.airway.net.u[br] - self.flow_sm[k]);
                crate::airway::network::tiny(&mut self.flow_sm[k]);
            }
        }
    }

    /// Contact constraint: articulators cannot travel into the palate. Beyond `max_penetration` of
    /// tissue compression, the tongue tip/body is projected back along the contact normal and its
    /// inward velocity removed (inelastic). Keeps held closures still (no air pumping), makes
    /// releases start at the surface, and keeps the drawn anatomy physical.
    fn enforce_contacts(&mut self) -> bool {
        let tract = &self.airway.tract;
        let k = tract.scale();
        let lim = -self.max_penetration * k;
        let mut changed = false;
        let mut fix = |artic: &mut ArticulatorBank, d: f64, n: Vec2, kx: ArticKey, ky: ArticKey| {
            if !(d < lim) {
                return;
            }
            changed = true;
            let depth = lim - d; // > 0, body cm
            // body → template displacement (oral x is compressed by 0.86 in the template map)
            let sx = (if artic.x.get(kx) > 0.5 { 1.0 / 0.86 } else { 1.0 }) / k;
            let sy = 1.0 / k;
            *artic.x.get_mut(kx) += n.x * depth * sx;
            *artic.x.get_mut(ky) += n.y * depth * sy;
            let (ix, iy) = (kx.index(), ky.index());
            let vn = artic.v[ix] * n.x / sx + artic.v[iy] * n.y / sy; // normal velocity (body units)
            if vn < 0.0 {
                artic.v[ix] -= vn * n.x * sx;
                artic.v[iy] -= vn * n.y * sy;
            }
        };
        let (ct, ctn, cb, cbn) = (tract.contact_tip, tract.contact_tip_n, tract.contact_body, tract.contact_body_n);
        fix(&mut self.artic, ct, ctn, ArticKey::TtX, ArticKey::TtY);
        fix(&mut self.artic, cb, cbn, ArticKey::TbX, ArticKey::TbY);
        changed
    }

    /// How many of the voice's decaying states are denormal numbers (for tests: none should be;
    /// see `AirwayNetwork::flush_tiny`).
    pub fn denormal_states(&self) -> usize {
        use crate::airway::network::is_denormal;
        let own = [self.gate, self.dc_x, self.dc_y, self.lim_env, self.p_lung_now, self.lung_flow, self.obstruent_exp, self.tb_horn_lp, self.tb_sc_env, self.tb_prev_in];
        let artic = ArticKey::ALL.iter().filter(|k| is_denormal(self.artic.x.get(**k))).count() + self.artic.v.iter().filter(|v| is_denormal(**v)).count();
        self.airway.net.denormal_states()
            + self.glottis.denormal_states()
            + self.two_mass.denormal_states()
            + self.syrinx_l.denormal_states()
            + self.syrinx_r.denormal_states()
            + self.brass_reed.denormal_states()
            + self.ventricular.denormal_states()
            + self.wakita.denormal_states()
            + own.iter().filter(|x| is_denormal(**x)).count()
            + self.flow_sm.iter().filter(|x| is_denormal(**x)).count()
            + artic
    }

    /// Fill a telemetry snapshot and reset the accumulators.
    pub fn telemetry(&mut self, out: &mut VoiceTelemetry) {
        let n_t = self.airway.n_ph + self.airway.n_or;
        out.artic.clear();
        out.artic.extend(ArticKey::ALL.iter().map(|k| self.artic.x.get(*k) as f32));
        debug_assert_eq!(out.artic.len(), N_ARTIC);
        let c = js_max(1.0, self.rms_count as f64);
        out.pressure_rms.clear();
        out.pressure_rms.extend((0..n_t).map(|k| sqrt(self.rms_acc[k] / c) as f32));
        self.rms_acc.fill(0.0);
        self.rms_count = 0;
        // phase-locked glottal scope: two most recent complete cycles
        let mut start = (self.scope_pos + SCOPE_LEN - 1024) % SCOPE_LEN;
        let mut len = 1024usize;
        if self.cycle_idx >= 3 && self.glottis.voicing > 0.2 {
            let c2 = self.cycle_starts[(self.cycle_idx - 3) & 7];
            let c0 = self.cycle_starts[(self.cycle_idx - 1) & 7];
            let span = (c0 + SCOPE_LEN - c2) % SCOPE_LEN;
            if span > 8 && span < SCOPE_LEN / 2 {
                start = c2;
                len = span;
            }
        }
        out.glottal_area.clear();
        out.glottal_flow.clear();
        for i in 0..SCOPE_POINTS {
            let idx = (start + (i * len) / SCOPE_POINTS) % SCOPE_LEN;
            out.glottal_area.push(self.scope_area[idx]);
            out.glottal_flow.push(self.scope_flow[idx]);
        }
        let mut noise_level = 0.0;
        let mut noise_node = -1i32;
        for s in self.airway.net.noise_sources() {
            if s.level > noise_level {
                noise_level = s.level;
                noise_node = s.src as i32;
            }
        }
        let out_rms = sqrt(self.out_acc / js_max(1.0, self.out_count as f64));
        self.out_acc = 0.0;
        self.out_count = 0;
        out.ph_areas.clear();
        out.ph_areas.extend(self.airway.ph_areas.iter().map(|x| *x as f32));
        out.or_areas.clear();
        out.or_areas.extend(self.airway.or_areas.iter().map(|x| *x as f32));
        out.ph_len = self.airway.ph_len;
        out.or_len = self.airway.or_len;
        out.flow.clear();
        out.flow.extend(self.flow_sm.iter().map(|x| *x as f32));
        out.velum_port = self.airway.frame.as_ref().map_or(0.0, |f| f.velum_port);
        out.f0 = self.glottis.f0_now;
        out.voicing = self.glottis.voicing;
        out.p_lung = self.p_lung_now / CM_H2O; // the pressure applied, not the ramp's target
        out.out_rms = out_rms;
        out.noise_level = noise_level;
        out.noise_node = noise_node;
        out.gate = self.gate;
        out.clock = self.clock;
        out.active.clear();
        // room for every label it can hold, so the first labelled gesture does not allocate
        out.active.reserve(4);
        for g in self.score.active_at(self.clock) {
            if out.active.len() == 4 {
                break;
            }
            if let Some(l) = g.label
                && !l.is_empty()
                && l.as_str() != "breath"
                && l.as_str() != "pitch"
            {
                out.active.push(l);
            }
        }
        let _ = n_t;
    }
}
