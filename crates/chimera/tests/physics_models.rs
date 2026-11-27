//! Classic physical-modeling upgrades (ElfChimera):
//! 1. Glottis: Fant LF '85 (`1`) & Ishizaka–Flanagan / Story–Titze Two-Mass '72/'95 (`2`)
//! 2. Airway boundary losses: Kirchhoff / Sondhi–Schroeter '87 (`1`)
//! 3. Fricatives & sublingual cavity: Shadle '85/'90 (`1`)
//! 4. Jaw–tongue & high-pitch resonance tuning: Mermelstein / Maeda / Sundberg '75 (`1`)

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use chimera::anatomy::human::{ArticKey, ArticPatch, BodyMix, HumanVocalTract, NEUTRAL};
use chimera::engine::Engine;
use chimera::phonetics::inventory::phoneme;
use chimera::voice::human_voice::{DEFAULT_SOURCE, HumanVoice, SourcePatch};

struct CountingAlloc;

thread_local! {
    static ALLOC_COUNT: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOC_COUNT.with(|c| c.set((c.get().0 + 1, c.get().1)));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        ALLOC_COUNT.with(|c| c.set((c.get().0, c.get().1 + 1)));
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOC_COUNT.with(|c| c.set((c.get().0 + 1, c.get().1)));
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let e: f64 = x.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (e / x.len() as f64).sqrt()
}

fn hf_tilt_db(x: &[f32]) -> f64 {
    let d: f64 = x.windows(2).map(|w| ((w[1] - w[0]) as f64).powi(2)).sum();
    let e: f64 = x.iter().map(|&s| (s as f64).powi(2)).sum::<f64>().max(1e-24);
    10.0 * (d / e).log10()
}

fn autocorr_f0(x: &[f32], fs: f64, f_min: f64, f_max: f64) -> f64 {
    let lag_min = (fs / f_max).floor() as usize;
    let lag_max = (fs / f_min).ceil().min((x.len() / 2) as f64) as usize;
    let mut best_lag = lag_min;
    let mut best_r = f64::NEG_INFINITY;
    for lag in lag_min..=lag_max {
        let mut num = 0.0f64;
        let mut den_a = 0.0f64;
        let mut den_b = 0.0f64;
        for i in 0..(x.len() - lag) {
            let a = x[i] as f64;
            let b = x[i + lag] as f64;
            num += a * b;
            den_a += a * a;
            den_b += b * b;
        }
        let r = num / (den_a * den_b).sqrt().max(1e-20);
        if r > best_r {
            best_r = r;
            best_lag = lag;
        }
    }
    fs / best_lag as f64
}

/// Goertzel / DFT band power helper over `[f_lo, f_hi]` Hz.
fn band_power(x: &[f32], fs: f64, f_lo: f64, f_hi: f64, steps: usize) -> f64 {
    let n = x.len();
    let mut sum = 0.0;
    for k in 0..steps {
        let f = f_lo + (f_hi - f_lo) * (k as f64 / (steps.max(2) - 1) as f64);
        let w = 2.0 * std::f64::consts::PI * f / fs;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for &sample in x {
            let s0 = sample as f64 + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let p = s1 * s1 + s2 * s2 - coeff * s1 * s2;
        sum += p / (n as f64 * n as f64);
    }
    sum / steps as f64
}

#[test]
fn stock_defaults_are_zero_across_source_and_engine() {
    assert_eq!(DEFAULT_SOURCE.glottis_model, 0);
    assert_eq!(DEFAULT_SOURCE.loss_model, 0);
    assert_eq!(DEFAULT_SOURCE.fricative_model, 0);
    assert_eq!(DEFAULT_SOURCE.resonance_tuning, 0);
    let e = Engine::new(48000.0);
    let s = &e.voice().source;
    assert_eq!((s.glottis_model, s.loss_model, s.fricative_model, s.resonance_tuning), (0, 0, 0, 0));
}

#[test]
fn fant_lf_and_two_mass_glottis_oscillate_lock_pitch_and_stay_finite() {
    for fs in [32000.0, 44100.0, 48000.0, 96000.0] {
        for (body, f0) in [(BodyMix::MALE, 110.0), (BodyMix::FEMALE, 220.0), (BodyMix::CHILD, 330.0), (BodyMix::FEMALE, 523.25)] {
            for model in [1u8, 2u8] {
                let mut e = Engine::new(fs);
                e.set_body(body);
                e.set_source(&SourcePatch {
                    f0: Some(f0),
                    pressure: Some(9.0),
                    tension: Some(0.55),
                    vibrato_depth: Some(0.0),
                    drift: Some(0.0),
                    roughness: Some(0.0),
                    glottis_model: Some(model),
                    ..Default::default()
                });
                e.set_gate(1.0);
                let n = (fs * 0.45) as usize;
                let mut out = vec![0.0f32; n];
                e.render(&mut out);
                assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0), "non-finite or runaway sample at fs={fs}, body={body:?}, f0={f0}, model={model}");
                let tail = &out[n / 2..];
                let r = rms(tail);
                assert!(r > 0.004, "silent output ({r}) at fs={fs}, body={body:?}, f0={f0}, model={model}");
                let est = autocorr_f0(tail, fs, f0 * 0.65, f0 * 1.45);
                let cents = 1200.0 * (est / f0).log2().abs();
                assert!(cents < 95.0, "pitch off by {cents:.1} cents (got {est:.1} Hz vs {f0:.1} Hz) for model={model}, fs={fs}, body={body:?}");

                // Release gate and verify clean decay with zero denormal states
                e.set_gate(0.0);
                let mut decay = vec![0.0f32; (fs * 0.4) as usize];
                e.render(&mut decay);
                assert_eq!(e.denormal_states(), 0, "denormals left after release for model={model}, fs={fs}");
            }
        }
    }

    // Fant LF return phase produces stronger upper-harmonic tilt than Stock raised-cosine at pressed/bright phonation
    let render_tilt = |model: u8| {
        let mut v = HumanVoice::with_defaults(48000.0);
        v.set_source(&SourcePatch {
            f0: Some(130.0),
            pressure: Some(9.0),
            tension: Some(0.75),
            brightness: Some(0.7),
            breathiness: Some(0.02),
            roughness: Some(0.0),
            drift: Some(0.0),
            glottis_model: Some(model),
            ..Default::default()
        });
        v.set_gate(1.0);
        let mut out = vec![0.0f32; 32000];
        for c in out.chunks_mut(128) {
            v.render(c);
        }
        hf_tilt_db(&out[16000..])
    };
    let stock_tilt = render_tilt(0);
    let lf_tilt = render_tilt(1);
    assert!(lf_tilt > stock_tilt + 0.4, "Fant LF should enrich upper harmonics over Stock: stock={stock_tilt:.2} dB, lf={lf_tilt:.2} dB");
}

#[test]
fn kirchhoff_sondhi_loss_damps_high_frequencies_and_stays_passive() {
    let render_loss = |loss_model: u8, fs: f64| {
        let mut v = HumanVoice::with_defaults(fs);
        v.set_source(&SourcePatch {
            f0: Some(120.0),
            pressure: Some(8.5),
            tension: Some(0.65),
            brightness: Some(0.6),
            breathiness: Some(0.0),
            roughness: Some(0.0),
            drift: Some(0.0),
            loss_model: Some(loss_model),
            ..Default::default()
        });
        v.set_gate(1.0);
        let n = (fs * 0.4) as usize;
        let mut out = vec![0.0f32; n];
        for c in out.chunks_mut(128) {
            v.render(c);
        }
        assert!(out.iter().all(|x| x.is_finite()));
        let tail = &out[n / 2..];
        let low = band_power(tail, fs, 200.0, 900.0, 24);
        let high = band_power(tail, fs, 2800.0, 7000.0, 36);
        v.set_gate(0.0);
        let mut rel = vec![0.0f32; (fs * 0.35) as usize];
        for c in rel.chunks_mut(128) {
            v.render(c);
        }
        assert_eq!(v.denormal_states(), 0);
        10.0 * (high / low.max(1e-24)).log10()
    };

    for fs in [32000.0, 48000.0, 96000.0] {
        let stock_hf = render_loss(0, fs);
        let kirchhoff_hf = render_loss(1, fs);
        assert!(
            kirchhoff_hf < stock_hf - 0.3,
            "Kirchhoff √ω viscous + wall thermal losses must attenuate HF/LF ratio at fs={fs}: stock={stock_hf:.2} dB, kirchhoff={kirchhoff_hf:.2} dB"
        );
    }
}

#[test]
fn shadle_fricative_model_engages_sublingual_cavity_velar_wall_jet_and_rolloff() {
    chimera::init();
    // 1. Postalveolar /ʃ/ vs alveolar /s/: sublingual cavity engages on /ʃ/ and shifts centroid lower than /s/
    let fric_spectrum = |ipa: &str, tip_free: bool, fricative_model: u8| {
        let artic = phoneme(ipa, BodyMix::MALE).unwrap_or_else(|| panic!("missing phoneme {ipa}")).targets;
        let mut v = HumanVoice::with_defaults(48000.0);
        v.set_articulation(&artic, Some(tip_free));
        v.set_source(&SourcePatch {
            voiced: Some(false),
            pressure: Some(9.5),
            fricative_model: Some(fricative_model),
            ..Default::default()
        });
        v.set_gate(1.0);
        let mut out = vec![0.0f32; 24000];
        for c in out.chunks_mut(128) {
            v.render(c);
        }
        assert!(out.iter().all(|x| x.is_finite()));
        let tail = &out[9600..];
        let velar_band = band_power(tail, 48000.0, 900.0, 3600.0, 28);
        let mid_lo = band_power(tail, 48000.0, 1800.0, 4200.0, 28);
        let mid_hi = band_power(tail, 48000.0, 4500.0, 8500.0, 28);
        let ultra = band_power(tail, 48000.0, 11000.0, 18000.0, 28);
        let c_level = v.airway.net.noise_sources().get(1).map_or(0.0, |s| s.level);
        (v.airway.sublingual_area, rms(tail), velar_band, mid_lo, mid_hi, ultra, c_level)
    };

    let (sub_stock, _, _, _, sh_hi_stock, sh_ultra_stock, _) = fric_spectrum("ʃ", false, 0);
    let (sub_shadle_sh, sh_rms, _, sh_lo, sh_hi, sh_ultra, _) = fric_spectrum("ʃ", false, 1);
    let (sub_shadle_s, s_rms, _, s_lo, s_hi, _, _) = fric_spectrum("s", false, 1);

    assert_eq!(sub_stock, 0.0, "Stock fricative model must keep sublingual side branch closed");
    assert!(
        sub_shadle_sh > 0.25 && sub_shadle_sh > sub_shadle_s,
        "Shadle fricative model must open sublingual cavity more on /ʃ/ ({sub_shadle_sh:.3}) than /s/ ({sub_shadle_s:.3})"
    );
    assert!(sh_rms > 5e-4 && s_rms > 5e-4, "both /ʃ/ ({sh_rms}) and /s/ ({s_rms}) must radiate audible turbulence");
    assert!(
        sh_lo / sh_hi.max(1e-24) > s_lo / s_hi.max(1e-24),
        "/ʃ/ must concentrate more 1.8-4.2 kHz energy relative to 4.5-8.5 kHz than /s/"
    );
    // 4-pole -24 dB/oct rolloff suppresses ultrasonic >11 kHz hiss relative to 4.5-8.5 kHz band
    let stock_ultra_ratio = sh_ultra_stock / sh_hi_stock.max(1e-24);
    let shadle_ultra_ratio = sh_ultra / sh_hi.max(1e-24);
    assert!(
        shadle_ultra_ratio < stock_ultra_ratio,
        "Shadle 4-pole jet rolloff must reduce >11 kHz ultrasonic share: stock={stock_ultra_ratio:.4}, shadle={shadle_ultra_ratio:.4}"
    );

    // 2. Velar /x/ grazing wall-jet source (~1.4 kHz quarter-wave front cavity) when far from incisors
    let (_, _, x_velar_stock, _, _, _, x_src_stock) = fric_spectrum("x", true, 0);
    let (_, _, x_velar_shadle, _, _, _, x_src_shadle) = fric_spectrum("x", true, 1);
    assert!(
        x_src_shadle > x_src_stock * 2.0 && x_velar_shadle > x_velar_stock * 1.15,
        "Shadle grazing palatal/velar wall-jet should strengthen velar /x/ over Stock: src {x_src_stock:.4e}->{x_src_shadle:.4e}, band {x_velar_stock:.4e}->{x_velar_shadle:.4e}"
    );
}

#[test]
fn sundberg_resonance_tuning_couples_jaw_to_tongue_and_opens_high_notes() {
    // 1. Direct anatomical coupling (Mermelstein 1973 / Maeda 1990): jaw opening lowers oral roof-to-tongue
    //    distance (raises oral area, narrows lower pharynx via hydrostat) even with fixed tbX/tbY.
    let mut tract_stock = HumanVocalTract::new(BodyMix::MALE.body());
    let mut tract_coupled = HumanVocalTract::new(BodyMix::MALE.body());
    tract_coupled.jaw_tongue_coupling = true;

    let mut closed = NEUTRAL;
    closed.jaw = 0.2;
    let mut open = NEUTRAL;
    open.jaw = 1.8;

    let f_closed_stock = tract_stock.compute_new(&closed);
    let f_open_stock = tract_stock.compute_new(&open);
    let f_closed_coupled = tract_coupled.compute_new(&closed);
    let f_open_coupled = tract_coupled.compute_new(&open);

    let mid_oral = f_open_stock.grid.len() * 3 / 4;
    let delta_stock = f_open_stock.grid[mid_oral].area - f_closed_stock.grid[mid_oral].area;
    let delta_coupled = f_open_coupled.grid[mid_oral].area - f_closed_coupled.grid[mid_oral].area;
    assert!(
        delta_coupled > delta_stock + 0.8,
        "Jaw-coupled tongue carriage must open oral cavity with jaw: stock ΔA={delta_stock:.3}, coupled ΔA={delta_coupled:.3}"
    );

    // 2. Sundberg (1975) high-pitch F1 >= f0 jaw/lip opening on soprano D5 (587.33 Hz)
    let render_high = |tuning: u8| {
        let mut e = Engine::new(48000.0);
        e.set_body(BodyMix::FEMALE);
        e.set_artic(&ArticPatch::default().with(ArticKey::Jaw, 0.25).with(ArticKey::LipAp, 0.35), Some(true));
        e.set_source(&SourcePatch {
            f0: Some(587.33),
            pressure: Some(10.0),
            resonance_tuning: Some(tuning),
            ..Default::default()
        });
        e.set_gate(1.0);
        let mut out = vec![0.0f32; 24000];
        e.render(&mut out);
        assert!(out.iter().all(|x| x.is_finite()));
        e.voice().artic.effective.jaw
    };
    let jaw_off = render_high(0);
    let jaw_sundberg = render_high(1);
    assert!(
        jaw_sundberg > jaw_off + 0.45,
        "Sundberg resonance tuning must open the jaw on high soprano notes: off={jaw_off:.3}, sundberg={jaw_sundberg:.3}"
    );
}

#[test]
fn live_switching_all_physics_models_allocates_zero_bytes() {
    let mut e = Engine::new(48000.0);
    e.set_body(BodyMix::FEMALE);
    e.set_gate(1.0);
    let mut buf = [0.0f32; 256];
    // Warm up once
    e.render(&mut buf);

    let before = ALLOC_COUNT.with(|c| c.get());
    for g in [0u8, 1, 2, 0, 2, 1] {
        for l in [0u8, 1] {
            for f in [0u8, 1] {
                for r in [0u8, 1] {
                    e.set_source(&SourcePatch {
                        f0: Some(220.0 + 40.0 * g as f64),
                        glottis_model: Some(g),
                        loss_model: Some(l),
                        fricative_model: Some(f),
                        resonance_tuning: Some(r),
                        ..Default::default()
                    });
                    e.render(&mut buf);
                    assert!(buf.iter().all(|x| x.is_finite()));
                }
            }
        }
    }
    let after = ALLOC_COUNT.with(|c| c.get());
    assert_eq!(
        (after.0 - before.0, after.1 - before.1),
        (0, 0),
        "live physics model switching allocated/freed on the audio thread"
    );
}
