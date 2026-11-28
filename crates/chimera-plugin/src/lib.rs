//! CHIMERA as an audio plugin: MIDI notes sing, speak or beatbox. nih-plug makes it a
//! CLAP plugin and `clap-wrapper` adds VST3 and AUv2 to the same binary. The editor is the system's
//! webview showing the React UI: WKWebView on macOS, WebView2 on Windows, and on Linux the user's web
//! browser. See docs/plugin.md.

use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Instant;

use chimera::phonetics::english::EnglishG2P;
use chimera::voice::human_voice::DEFAULT_SOURCE;
use nih_plug::prelude::*;

pub mod bridge;
#[cfg(target_os = "linux")]
mod browser;
pub mod close_mic;
pub mod core;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod editor;
pub mod http;
pub mod speech;

use self::close_mic::StereoBaffle;
use self::core::{BREATH_MAX, Core, Event, MIN_SAMPLE_RATE, Prepared, Settings, Shared, Transport, VoiceParams};

/// The pronouncing dictionary, parsed once (off the audio thread).
pub fn g2p() -> &'static EnglishG2P {
    static G2P: OnceLock<EnglishG2P> = OnceLock::new();
    G2P.get_or_init(|| {
        static GZ: &[u8] = include_bytes!("../../../public/data/cmudict.txt.gz");
        let mut text = String::new();
        let mut g = EnglishG2P::new();
        if flate2::read::GzDecoder::new(GZ).read_to_string(&mut text).is_ok() {
            g.load_dict(&text);
        }
        g
    })
}

/// Build the instrument from the project, as the host activates or restores it. `None` below
/// [`MIN_SAMPLE_RATE`].
///
/// The transaction comes before reading the settings: a command from the page then either finished
/// first, and is in them, or waits and finds a new revision, and is dropped. Read outside it, an edit
/// landing in between would be saved and shown but never reach the audio thread.
pub fn rebuild(params: &ChimeraParams, shared: &Shared, voice: VoiceParams, fs: f64) -> Option<Core> {
    let _together = shared.transaction();
    let settings = params.settings.read().unwrap_or_else(|e| e.into_inner()).clone();
    let prepared = Prepared::of(&settings, shared);
    shared.restart(fs);
    // below this the airway goes unstable: stay silent rather than refusing to activate, which
    // some hosts' plugin scans treat as an error
    let core = (fs >= MIN_SAMPLE_RATE).then(|| Core::new(fs, &settings, &prepared, voice, shared));
    shared.adopt(prepared);
    core
}

/// The host parameters. Their IDs are permanent once released: saved projects refer to them.
#[derive(Params)]
pub struct ChimeraParams {
    #[id = "gain"]
    pub gain: FloatParam,
    /// vibrato depth on held vowels (cents)
    #[id = "vibrato"]
    pub vibrato: FloatParam,
    #[id = "vibrato_rate"]
    pub vibrato_rate: FloatParam,
    /// lung pressure (cmH2O)
    #[id = "breath"]
    pub breath: FloatParam,
    #[id = "pressed"]
    pub pressed: FloatParam,
    #[id = "bright"]
    pub bright: FloatParam,
    #[id = "breathy"]
    pub breathy: FloatParam,
    #[id = "rough"]
    pub rough: FloatParam,
    #[id = "fry"]
    pub fry: FloatParam,
    #[id = "glide"]
    pub glide: FloatParam,
    /// the singer's ring: the tube narrowed just above the folds
    #[id = "ring"]
    pub ring: FloatParam,
    /// glottal excitation model: 0 Stock, 1 Fant LF '85, 2 Two-Mass '72/'95
    #[id = "glottis_model"]
    pub glottis_model: FloatParam,
    /// airway boundary-layer losses: 0 Stock, 1 Kirchhoff–Sondhi '87
    #[id = "loss_model"]
    pub loss_model: FloatParam,
    /// fricative aeroacoustics: 0 Stock, 1 Shadle '85
    #[id = "fricative_model"]
    pub fricative_model: FloatParam,
    /// jaw–tongue carriage & high-note F1>=f0 opening: 0 Off, 1 Sundberg '75
    #[id = "res_tuning"]
    pub res_tuning: FloatParam,
    /// decoupled vocal-tract length multiplier (0.65 Elf .. 1.55 Giant)
    #[id = "tract_scale"]
    pub tract_scale: FloatParam,
    /// pharynx-to-oral length ratio (0.65 Bright .. 1.45 Deep)
    #[id = "pharynx_warp"]
    pub pharynx_warp: FloatParam,
    /// oropharyngeal belting constrictor & mouth horn flare
    #[id = "belt"]
    pub belt: FloatParam,
    /// dynamic ventricular false-fold subharmonic growl
    #[id = "growl"]
    pub growl: FloatParam,
    /// throat/cheek wall contact-mic sub-fundamental blend
    #[id = "throat_mic"]
    pub throat_mic: FloatParam,
    /// second-bronchus harmony interval (-12..+12 st) for Syrinx hybrid glottis
    #[id = "syrinx_interval"]
    pub syrinx_interval: FloatParam,
    /// 1973 Heil Talk Box carrier mix (external sidechain audio or internal PolyBLEP sawtooth)
    #[id = "talkbox"]
    pub talkbox: FloatParam,
    /// multi-throat ensemble: 0 Solo, 1 Doubler, 2 SATB Choir
    #[id = "ensemble"]
    pub ensemble: FloatParam,
    /// stereo/anatomical detune & timing spread across ensemble throats
    #[id = "ensemble_spread"]
    pub ensemble_spread: FloatParam,
    /// growl distortion regime: 0 Kargyraa, 1 Aryepiglottic, 2 Bifurcation, 3 Fry Scream
    #[id = "growl_mode"]
    pub growl_mode: FloatParam,
    /// Steinecke & Herzel (1995) left-right vocal-fold asymmetry
    #[id = "asymmetry"]
    pub asymmetry: FloatParam,
    /// Tuvan Sygyt harmonic overtone laser lock
    #[id = "overtone_focus"]
    pub overtone_focus: FloatParam,
    /// atmosphere gas mixture (-1 SF6 demon gas .. 0 Air .. +1 Heliox)
    #[id = "atmosphere"]
    pub atmosphere: FloatParam,
    /// throat wall material: 0 Flesh, 1 Bullfrog Sac, 2 Carved Bone, 3 Bronze Cyborg
    #[id = "wall_material"]
    pub wall_material: FloatParam,
    /// ingressive ("inhaled") phonation: 0 Exhale, 1 Inhale
    #[id = "ingressive"]
    pub ingressive: FloatParam,
    /// Character / Age "Voice DNA" macro (-1 Sprite .. 0 Stock .. +1 Cave Elder)
    #[id = "voice_dna"]
    pub voice_dna: FloatParam,
    /// Wakita (1973) live sidechain mouth puppeteer mix
    #[id = "shadow_puppet"]
    pub shadow_puppet: FloatParam,
    /// pre-beat consonant lookahead (180 ms PDC) in Sing mode
    #[id = "sing_pdc"]
    pub sing_pdc: FloatParam,
    /// global close-mic proximity EQ + compressor across all modes
    #[id = "studio_mic"]
    pub studio_mic: FloatParam,
    /// 100% mono-compatible mid/side head-baffle stereo width
    #[id = "stereo_width"]
    pub stereo_width: FloatParam,
    /// transport start or a loop puts the lyrics back at the start syllable
    #[id = "restart"]
    pub restart: BoolParam,
    /// MIDI channels 1–15 are MPE note channels (lower zone)
    #[id = "mpe"]
    pub mpe: BoolParam,
    #[persist = "settings"]
    pub settings: RwLock<Settings>,
    /// the editor window's size (points)
    #[persist = "window"]
    pub window: RwLock<(u32, u32)>,
}

fn percent(name: &str, default: f64) -> FloatParam {
    FloatParam::new(name, default as f32, FloatRange::Linear { min: 0.0, max: 1.0 }).with_unit(" %").with_value_to_string(formatters::v2s_f32_percentage(0)).with_string_to_value(formatters::s2v_f32_percentage())
}

fn choice(name: &str, default: u8, labels: &'static [&'static str]) -> FloatParam {
    let max = (labels.len().saturating_sub(1)) as f32;
    FloatParam::new(name, default as f32, FloatRange::Linear { min: 0.0, max })
        .with_step_size(1.0)
        .with_value_to_string(Arc::new(move |v| {
            let idx = (v.round() as isize).clamp(0, labels.len() as isize - 1) as usize;
            labels[idx].to_string()
        }))
        .with_string_to_value(Arc::new(move |t| {
            let q = t.trim().to_ascii_lowercase();
            if let Ok(n) = q.parse::<f32>() {
                return Some(n.round().clamp(0.0, max));
            }
            labels.iter().position(|l| l.to_ascii_lowercase().starts_with(&q)).map(|i| i as f32)
        }))
}

impl Default for ChimeraParams {
    fn default() -> Self {
        let s = DEFAULT_SOURCE;
        Self {
            gain: FloatParam::new("Gain", 0.0, FloatRange::Linear { min: -30.0, max: 12.0 }).with_smoother(SmoothingStyle::Linear(20.0)).with_step_size(0.1).with_unit(" dB"),
            vibrato: FloatParam::new("Vibrato", 35.0, FloatRange::Linear { min: 0.0, max: 120.0 }).with_step_size(1.0).with_unit(" ct"),
            vibrato_rate: FloatParam::new("Vibrato Rate", s.vibrato_rate as f32, FloatRange::Linear { min: 3.5, max: 7.5 }).with_step_size(0.1).with_unit(" Hz"),
            breath: FloatParam::new("Breath", s.pressure as f32, FloatRange::Linear { min: 2.0, max: BREATH_MAX }).with_step_size(0.1).with_unit(" cmH2O"),
            pressed: percent("Pressed", s.tension),
            bright: percent("Bright", s.brightness),
            breathy: percent("Breathy", s.breathiness),
            rough: percent("Rough", s.roughness),
            fry: percent("Fry", s.fry),
            glide: FloatParam::new("Glide", s.glide as f32, FloatRange::Skewed { min: 0.005, max: 0.6, factor: FloatRange::skew_factor(-2.0) }).with_unit(" ms").with_value_to_string(Arc::new(|v| format!("{:.0}", v * 1000.0))).with_string_to_value(Arc::new(|t| t.trim().trim_end_matches("ms").trim().parse::<f32>().ok().map(|v| v / 1000.0))),
            ring: percent("Ring", 0.0),
            glottis_model: choice("Glottis Model", s.glottis_model, &["Stock", "Fant LF '85", "Two-Mass '72", "Syrinx '01", "Brass Reed '65"]),
            loss_model: choice("Wall Loss", s.loss_model, &["Stock", "Kirchhoff '87"]),
            fricative_model: choice("Fricative Model", s.fricative_model, &["Stock", "Shadle '85"]),
            res_tuning: choice("Resonance Tuning", s.resonance_tuning, &["Off", "Sundberg '75", "Haskins '89"]),
            tract_scale: FloatParam::new("Tract Scale", s.tract_scale as f32, FloatRange::Linear { min: 0.65, max: 1.55 }).with_unit(" %").with_value_to_string(formatters::v2s_f32_percentage(0)).with_string_to_value(formatters::s2v_f32_percentage()),
            pharynx_warp: FloatParam::new("Pharynx Warp", s.pharynx_warp as f32, FloatRange::Linear { min: 0.65, max: 1.45 }).with_unit(" %").with_value_to_string(formatters::v2s_f32_percentage(0)).with_string_to_value(formatters::s2v_f32_percentage()),
            belt: percent("Belt", s.belt),
            growl: percent("Growl", s.growl),
            throat_mic: percent("Throat Mic", s.throat_mic),
            syrinx_interval: FloatParam::new("Syrinx Harmony", s.syrinx_interval as f32, FloatRange::Linear { min: -12.0, max: 12.0 }).with_step_size(0.1).with_unit(" st"),
            talkbox: percent("Talkbox", s.talkbox),
            ensemble: choice("Ensemble", 0, &["Solo", "Doubler", "SATB Choir"]),
            ensemble_spread: percent("Ensemble Spread", 0.45),
            growl_mode: choice("Growl Mode", s.growl_mode, &["Kargyraa '01", "Aryepiglottic '04", "Bifurcation '95", "Fry Scream '96"]),
            asymmetry: percent("Fold Asymmetry", s.asymmetry),
            overtone_focus: percent("Sygyt Overtone", s.overtone_focus),
            atmosphere: FloatParam::new("Atmosphere Gas", s.atmosphere as f32, FloatRange::Linear { min: -1.0, max: 1.0 }).with_unit(" %").with_value_to_string(formatters::v2s_f32_percentage(0)).with_string_to_value(formatters::s2v_f32_percentage()),
            wall_material: choice("Wall Material", s.wall_material, &["Flesh", "Bullfrog Sac", "Carved Bone", "Bronze Cyborg"]),
            ingressive: choice("Airflow Direction", s.ingressive, &["Exhale", "Inhale"]),
            voice_dna: FloatParam::new("Voice DNA", s.voice_dna as f32, FloatRange::Linear { min: -1.0, max: 1.0 }).with_unit(" %").with_value_to_string(formatters::v2s_f32_percentage(0)).with_string_to_value(formatters::s2v_f32_percentage()),
            shadow_puppet: percent("Sidechain Puppet", s.shadow_puppet),
            sing_pdc: choice("Sing On-Beat PDC", 0, &["Live", "On-Beat 180ms"]),
            studio_mic: choice("Studio Mic FX", 0, &["Off", "On"]),
            stereo_width: percent("Stereo Width", 0.0),
            restart: BoolParam::new("Restart Lyrics On Play", true),
            mpe: BoolParam::new("MPE", true),
            settings: RwLock::new(Settings::default()),
            window: RwLock::new(bridge::WINDOW_DEFAULT),
        }
    }
}

impl ChimeraParams {
    pub fn voice(&self) -> VoiceParams {
        VoiceParams {
            vibrato: self.vibrato.value(),
            vibrato_rate: self.vibrato_rate.value(),
            breath: self.breath.value(),
            pressed: self.pressed.value(),
            bright: self.bright.value(),
            breathy: self.breathy.value(),
            rough: self.rough.value(),
            fry: self.fry.value(),
            glide: self.glide.value(),
            ring: self.ring.value(),
            glottis_model: self.glottis_model.value().round().clamp(0.0, 4.0) as u8,
            loss_model: self.loss_model.value().round().clamp(0.0, 1.0) as u8,
            fricative_model: self.fricative_model.value().round().clamp(0.0, 1.0) as u8,
            resonance_tuning: self.res_tuning.value().round().clamp(0.0, 2.0) as u8,
            tract_scale: self.tract_scale.value(),
            pharynx_warp: self.pharynx_warp.value(),
            belt: self.belt.value(),
            growl: self.growl.value(),
            throat_mic: self.throat_mic.value(),
            syrinx_interval: self.syrinx_interval.value(),
            talkbox: self.talkbox.value(),
            ensemble: self.ensemble.value().round().clamp(0.0, 2.0) as u8,
            ensemble_spread: self.ensemble_spread.value(),
            growl_mode: self.growl_mode.value().round().clamp(0.0, 3.0) as u8,
            asymmetry: self.asymmetry.value(),
            overtone_focus: self.overtone_focus.value(),
            atmosphere: self.atmosphere.value(),
            wall_material: self.wall_material.value().round().clamp(0.0, 3.0) as u8,
            ingressive: self.ingressive.value().round().clamp(0.0, 1.0) as u8,
            voice_dna: self.voice_dna.value(),
            shadow_puppet: self.shadow_puppet.value(),
            sing_pdc: self.sing_pdc.value() > 0.5,
            studio_mic: self.studio_mic.value() > 0.5,
            restart: self.restart.value(),
            mpe: self.mpe.value(),
        }
    }
}

pub struct Chimera {
    params: Arc<ChimeraParams>,
    shared: Arc<Shared>,
    /// None until active, and below [`MIN_SAMPLE_RATE`]
    core: Option<Core>,
    mono: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    sidechain: Vec<f32>,
    stereo: StereoBaffle,
}

impl Default for Chimera {
    fn default() -> Self {
        Self { params: Arc::new(ChimeraParams::default()), shared: Arc::new(Shared::default()), core: None, mono: Vec::new(), left: Vec::new(), right: Vec::new(), sidechain: Vec::new(), stereo: StereoBaffle::default() }
    }
}

/// A host note event as the core sees it.
fn core_event(ev: &NoteEvent<()>) -> Option<Event> {
    Some(match *ev {
        NoteEvent::NoteOn { note, velocity, channel, .. } => Event::NoteOn { midi: note, velocity: (velocity * 127.0) as f64, channel },
        NoteEvent::NoteOff { note, .. } => Event::NoteOff { midi: note },
        NoteEvent::Choke { .. } | NoteEvent::MidiCC { cc: 120 | 123, .. } => Event::AllOff,
        NoteEvent::MidiPitchBend { channel, value, .. } => Event::Bend { channel, value },
        NoteEvent::MidiChannelPressure { channel, pressure, .. } => Event::Pressure { channel, value: pressure },
        NoteEvent::PolyPressure { note, pressure, .. } => Event::KeyPressure { midi: note, value: pressure },
        NoteEvent::MidiCC { channel, cc: 74, value, .. } => Event::Slide { channel, value },
        _ => return None,
    })
}

impl Plugin for Chimera {
    const NAME: &'static str = "ElfChimera";
    const VENDOR: &'static str = "ElfWorks";
    const URL: &'static str = "https://github.com/Garthnesss/ElfChimera";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Talkbox Sidechain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(1)],
            names: PortNames { aux_inputs: &["Talkbox Sidechain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::WebEditor::new(self.params.clone(), self.shared.clone())))
    }

    #[cfg(target_os = "linux")]
    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(browser::BrowserEditor::new(self.params.clone(), self.shared.clone())))
    }

    // Runs where the host activates or restores, with `process` held off by nih-plug's plugin lock.
    fn initialize(&mut self, _layout: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        let fs = config.sample_rate as f64;
        self.core = rebuild(&self.params, &self.shared, self.params.voice(), fs);
        match &self.core {
            Some(core) => context.set_latency_samples(core.latency_samples()),
            None => nih_error!("ElfChimera needs a sample rate of at least {MIN_SAMPLE_RATE} Hz; it stays silent"),
        }
        let max_n = config.max_buffer_size as usize;
        self.mono = vec![0.0; max_n];
        self.left = vec![0.0; max_n];
        self.right = vec![0.0; max_n];
        self.sidechain = vec![0.0; max_n];
        self.stereo = StereoBaffle::new(fs);
        true
    }

    fn reset(&mut self) {
        if let Some(core) = self.core.as_mut() {
            core.reset();
        }
        self.stereo.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let started = Instant::now();
        let n = buffer.samples();
        let out = buffer.as_slice();
        let (shared, params) = (self.shared.clone(), self.params.clone());
        let (Some(core), false, true) = (self.core.as_mut(), shared.faulted.load(Ordering::Relaxed), n <= self.mono.len()) else {
            for ch in out.iter_mut() {
                ch.fill(0.0);
            }
            return ProcessStatus::KeepAlive;
        };
        let mono = &mut self.mono[..n];
        let left = &mut self.left[..n];
        let right = &mut self.right[..n];
        let has_sc = if let Some(sc_buf) = aux.inputs.first_mut() {
            let sc_n = sc_buf.samples().min(n);
            let sc_slices = sc_buf.as_slice();
            if sc_slices.len() >= 2 {
                for i in 0..sc_n {
                    self.sidechain[i] = 0.5 * (sc_slices[0][i] + sc_slices[1][i]);
                }
                self.sidechain[sc_n..n].fill(0.0);
                true
            } else if sc_slices.len() == 1 {
                self.sidechain[..sc_n].copy_from_slice(&sc_slices[0][..sc_n]);
                self.sidechain[sc_n..n].fill(0.0);
                true
            } else {
                false
            }
        } else {
            false
        };
        let sc_opt: Option<&[f32]> = has_sc.then_some(&self.sidechain[..n]);
        let voice = params.voice();
        let stereo_ensemble = voice.ensemble > 0;

        let ok = catch_unwind(AssertUnwindSafe(|| {
            let t = context.transport();
            let beats = t.pos_beats();
            let transport = Transport { playing: t.playing, position: beats.or_else(|| t.pos_samples().map(|s| s as f64)), beats, tempo: t.tempo, samples: n };
            core.begin_block(&voice, transport, &shared);
            // Beatbox and Sing pre-beat PDC report latency: nih-plug tells the host if this changed
            context.set_latency_samples(core.latency_samples());
            // split the block at each event, so notes start on their sample
            let mut at = 0;
            while let Some(ev) = context.next_event() {
                let t = (ev.timing() as usize).min(n);
                if t > at {
                    let sub_sc = sc_opt.map(|s| &s[at..t]);
                    if stereo_ensemble {
                        core.render_stereo_with_carrier(&mut left[at..t], &mut right[at..t], sub_sc);
                    } else {
                        core.render_with_carrier(&mut mono[at..t], sub_sc);
                    }
                    at = t;
                }
                if let Some(e) = core_event(&ev) {
                    core.event(e);
                }
            }
            if at < n {
                let sub_sc = sc_opt.map(|s| &s[at..n]);
                if stereo_ensemble {
                    core.render_stereo_with_carrier(&mut left[at..n], &mut right[at..n], sub_sc);
                } else {
                    core.render_with_carrier(&mut mono[at..n], sub_sc);
                }
            }
            core.end_block(n, &shared);
        }));
        let finite = if stereo_ensemble {
            left.iter().all(|x| x.is_finite()) && right.iter().all(|x| x.is_finite())
        } else {
            mono.iter().all(|x| x.is_finite())
        };
        // a panic, or a non-finite sample (an unstable airway): silence, for good, rather than
        // sending NaN into the host's mix bus
        if ok.is_err() || !finite {
            shared.faulted.store(true, Ordering::Relaxed);
            for ch in out.iter_mut() {
                ch.fill(0.0);
            }
            return ProcessStatus::KeepAlive;
        }

        if stereo_ensemble {
            for i in 0..n {
                mono[i] = 0.5 * (left[i] + right[i]);
            }
            shared.feed_scope(mono);
            for i in 0..n {
                let g = util::db_to_gain_fast(params.gain.smoothed.next());
                left[i] *= g;
                right[i] *= g;
                mono[i] *= g;
            }
            let width = params.stereo_width.value();
            if out.len() >= 2 {
                if width > 1e-5 {
                    self.stereo.process_stereo_in_place(left, right, width);
                }
                let (first, rest) = out.split_at_mut(1);
                first[0].copy_from_slice(left);
                rest[0].copy_from_slice(right);
                for ch in &mut rest[1..] {
                    ch.copy_from_slice(mono);
                }
            } else {
                for ch in out.iter_mut() {
                    ch.copy_from_slice(mono);
                }
            }
        } else {
            shared.feed_scope(mono);
            for x in mono.iter_mut() {
                *x *= util::db_to_gain_fast(params.gain.smoothed.next());
            }
            let width = params.stereo_width.value();
            if out.len() >= 2 && width > 1e-5 {
                let (first, rest) = out.split_at_mut(1);
                self.stereo.process_stereo(mono, first[0], rest[0], width);
                for ch in &mut rest[1..] {
                    ch.copy_from_slice(mono);
                }
            } else {
                for ch in out.iter_mut() {
                    ch.copy_from_slice(mono);
                }
            }
        }
        shared.note_load(started.elapsed().as_nanos() as u64, n);
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Chimera {
    const CLAP_ID: &'static str = "com.elfworks.elfchimera";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Physical-modelling singing voice with selectable classic physics");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Mono, ClapFeature::Stereo];
}

nih_export_clap!(Chimera);
clap_wrapper::export_vst3!();
clap_wrapper::export_auv2!();
