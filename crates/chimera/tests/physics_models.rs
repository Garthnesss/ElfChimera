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

#[test]
fn wave_a_anatomy_warp_growl_belt_and_throat_mic_behave_physically_and_zero_alloc() {
    use chimera::airway::frequency::{find_peaks, linspace, transfer_function};
    chimera::init();
    // 1. Decoupled Anatomy Warp & Belt: measure exact F1/F2 airway transfer-function resonances + finite audio
    let measure_formants = |tract_scale: f64, pharynx_warp: f64, belt: f64| {
        let mut e = Engine::new(48000.0);
        e.set_source(&SourcePatch {
            f0: Some(150.0),
            pressure: Some(9.0),
            vibrato_depth: Some(0.0),
            drift: Some(0.0),
            roughness: Some(0.0),
            tract_scale: Some(tract_scale),
            pharynx_warp: Some(pharynx_warp),
            belt: Some(belt),
            ..Default::default()
        });
        e.set_gate(1.0);
        let mut out = vec![0.0f32; 16000];
        e.render(&mut out);
        assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0));
        let aw = &e.voice().airway;
        let el = aw.net.linear_elements();
        let freqs = linspace(120.0, 4200.0, 1024);
        let tf = transfer_function(&el, aw.pharynx.first_node(), &freqs, &[aw.glottis_port]);
        let peaks = find_peaks(&tf.freqs, &tf.mag, 180.0);
        assert!(peaks.len() >= 2, "expected at least F1 and F2, got {peaks:?}");
        let (f1, f2) = (peaks[0].freq, peaks[1].freq);
        e.set_gate(0.0);
        let mut rel = vec![0.0f32; 16000];
        e.render(&mut rel);
        assert_eq!(e.denormal_states(), 0);
        (f1, f2)
    };
    let (f1_giant, f2_giant) = measure_formants(1.45, 1.30, 0.0);
    let (f1_stock, f2_stock) = measure_formants(1.0, 1.0, 0.0);
    let (f1_elf, f2_elf) = measure_formants(0.75, 0.72, 0.0);
    let (f1_belt, _) = measure_formants(1.0, 1.0, 0.9);
    assert!(
        f1_giant < f1_stock - 80.0 && f1_stock < f1_elf - 80.0,
        "F1 must scale inversely with tract warp: giant={f1_giant:.1} Hz, stock={f1_stock:.1} Hz, elf={f1_elf:.1} Hz"
    );
    assert!(
        f2_giant < f2_stock - 200.0 && f2_stock < f2_elf - 200.0,
        "F2 must scale inversely with tract/pharynx warp: giant={f2_giant:.1} Hz, stock={f2_stock:.1} Hz, elf={f2_elf:.1} Hz"
    );
    assert!(
        f1_belt > f1_stock + 90.0,
        "Oropharyngeal belting horn must raise F1 substantially over stock: stock={f1_stock:.1} Hz, belt={f1_belt:.1} Hz"
    );

    // 2. Ventricular false-fold growl generates f0/2 subharmonic energy on both Parametric and Two-Mass glottis
    for gm in [0u8, 2u8] {
        let subharmonic_share = |growl: f64| {
            let mut e = Engine::new(48000.0);
            e.set_source(&SourcePatch {
                f0: Some(200.0),
                pressure: Some(11.0),
                vibrato_depth: Some(0.0),
                drift: Some(0.0),
                roughness: Some(0.0),
                glottis_model: Some(gm),
                growl: Some(growl),
                ..Default::default()
            });
            e.set_gate(1.0);
            let mut out = vec![0.0f32; 28000];
            e.render(&mut out);
            assert!(out.iter().all(|x| x.is_finite()));
            let tail = &out[12000..];
            // f0 = 200 Hz -> subharmonic f0/2 = 100 Hz (and 3f0/2 = 300 Hz)
            let sub_p = band_power(tail, 48000.0, 92.0, 108.0, 9) + band_power(tail, 48000.0, 290.0, 310.0, 9);
            let f0_p = band_power(tail, 48000.0, 192.0, 208.0, 9);
            sub_p / f0_p.max(1e-24)
        };
        let clean = subharmonic_share(0.0);
        let growled = subharmonic_share(0.85);
        assert!(
            growled > clean * 1.5,
            "Ventricular growl must raise subharmonic/interharmonic energy (glottis_model={gm}): clean={clean:.5}, growled={growled:.5}"
        );
    }

    // 3. Throat contact mic boosts closed-lip nasal/stop wall murmur
    let closed_rms = |throat_mic: f64| {
        let mut e = Engine::new(48000.0);
        // Sealed lips AND sealed velum (voiced stop /b/ occlusion — only wall radiation escapes!)
        e.set_artic(&ArticPatch::default().with(ArticKey::LipAp, -0.3).with(ArticKey::Velum, -0.2), Some(true));
        e.set_source(&SourcePatch { f0: Some(110.0), pressure: Some(9.0), throat_mic: Some(throat_mic), ..Default::default() });
        e.set_gate(1.0);
        let mut out = vec![0.0f32; 9600];
        e.render(&mut out);
        rms(&out[2400..4800])
    };
    let dry_stop = closed_rms(0.0);
    let throat_stop = closed_rms(1.0);
    assert!(
        throat_stop > dry_stop * 2.2,
        "Throat contact mic must boost voiced-stop wall voice bar: dry={dry_stop:.5}, throat={throat_stop:.5}"
    );

    // 4. Zero heap allocations while sweeping all Wave A parameters live
    let mut e = Engine::new(48000.0);
    e.set_gate(1.0);
    let mut buf = [0.0f32; 256];
    e.render(&mut buf);
    let before = ALLOC_COUNT.with(|c| c.get());
    for step in 0..8 {
        let u = step as f64 / 7.0;
        e.set_source(&SourcePatch {
            tract_scale: Some(0.7 + 0.8 * u),
            pharynx_warp: Some(1.4 - 0.7 * u),
            belt: Some(u),
            growl: Some(1.0 - u),
            throat_mic: Some(u),
            ..Default::default()
        });
        e.render(&mut buf);
    }
    let after = ALLOC_COUNT.with(|c| c.get());
    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 0));
}

#[test]
fn wave_b_syrinx_brass_reed_haskins_and_talkbox_behave_physically_and_zero_alloc() {
    chimera::init();

    // 1. Syrinx ('01) dual-labia hybrid in HumanVoice: oscillates across sample rates and generates
    //    a genuine second independent pitch peak when `syrinx_interval` != 0.
    for fs in [32000.0, 48000.0, 96000.0] {
        for model in [3u8, 4u8] {
            let mut e = Engine::new(fs);
            e.set_source(&SourcePatch {
                f0: Some(180.0),
                pressure: Some(9.5),
                tension: Some(0.55),
                vibrato_depth: Some(0.0),
                drift: Some(0.0),
                roughness: Some(0.0),
                glottis_model: Some(model),
                syrinx_interval: Some(7.0),
                ..Default::default()
            });
            e.set_gate(1.0);
            let mut out = vec![0.0f32; (fs * 0.4) as usize];
            e.render(&mut out);
            assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0), "non-finite output for glottis_model={model} at fs={fs}");
            assert!(rms(&out[out.len() / 2..]) > 0.003, "silent output for glottis_model={model} at fs={fs}");
            e.set_gate(0.0);
            let mut rel = vec![0.0f32; (fs * 0.4) as usize];
            e.render(&mut rel);
            assert_eq!(e.denormal_states(), 0, "denormals after release for glottis_model={model} at fs={fs}");
        }
    }

    let syrinx_fifth_power = |interval: f64| {
        let mut e = Engine::new(48000.0);
        e.set_source(&SourcePatch {
            f0: Some(220.0),
            pressure: Some(9.5),
            tension: Some(0.5),
            vibrato_depth: Some(0.0),
            drift: Some(0.0),
            roughness: Some(0.0),
            glottis_model: Some(3),
            syrinx_interval: Some(interval),
            ..Default::default()
        });
        e.set_gate(1.0);
        let mut out = vec![0.0f32; 24000];
        e.render(&mut out);
        let tail = &out[8000..];
        // f0 = 220 Hz; +7 st = 329.63 Hz (not a harmonic of 220 Hz, whose harmonics are 220, 440, 660!)
        let p_fifth = band_power(tail, 48000.0, 322.0, 338.0, 9);
        let p_root = band_power(tail, 48000.0, 212.0, 228.0, 9);
        p_fifth / p_root.max(1e-24)
    };
    let unison_ratio = syrinx_fifth_power(0.0);
    let fifth_ratio = syrinx_fifth_power(7.0);
    assert!(
        fifth_ratio > unison_ratio * 4.0,
        "Syrinx +7 st interval must radiate an independent 330 Hz second voice over 220 Hz: unison={unison_ratio:.5}, fifth={fifth_ratio:.5}"
    );

    // 2. Haskins '89 + Rothenberg '68 active voiced-stop cavity expansion: engages on voiced /b/
    //    (lip_ap closed, velum closed, voiced=true) and stays off on voiceless /p/ (voiced=false).
    let run_stop = |res_tuning: u8, voiced: bool| {
        let mut e = Engine::new(48000.0);
        e.set_artic(&ArticPatch::default().with(ArticKey::Jaw, 0.9).with(ArticKey::LipAp, -0.3).with(ArticKey::Velum, -0.2), Some(true));
        e.set_source(&SourcePatch {
            f0: Some(120.0),
            pressure: Some(9.0),
            voiced: Some(voiced),
            resonance_tuning: Some(res_tuning),
            throat_mic: Some(0.4),
            ..Default::default()
        });
        e.set_gate(1.0);
        let mut out = vec![0.0f32; 7200];
        e.render(&mut out);
        assert!(out.iter().all(|x| x.is_finite()));
        (e.voice().obstruent_exp, e.voice().artic.effective.root, e.voice().artic.effective.larynx)
    };
    let (exp_stock, root_stock, lar_stock) = run_stop(0, true);
    let (exp_haskins_b, root_haskins_b, lar_haskins_b) = run_stop(2, true);
    let (exp_haskins_p, _, _) = run_stop(2, false);
    assert_eq!(exp_stock, 0.0);
    assert_eq!(exp_haskins_p, 0.0, "voiceless stop /p/ must not trigger voiced-obstruent cavity expansion");
    assert!(
        exp_haskins_b > 0.5 && root_haskins_b > root_stock + 0.2 && lar_haskins_b < lar_stock - 0.2,
        "Haskins89 + Rothenberg68 must advance tongue root and lower larynx on voiced /b/: exp={exp_haskins_b:.3}, root={root_haskins_b:.3}, lar={lar_haskins_b:.3}"
    );

    // 3. Sidechain Physical Talkbox (1973 Heil Talk Box in FDTD): external sawtooth shapes into distinct vowels
    //    even with vocal cords whispered/silent (`voiced = false`).
    let fs = 48000.0;
    let n = 16000usize;
    let carrier: Vec<f32> = (0..n).map(|i| 2.0 * (((i as f64 * 140.0) / fs).fract() as f32) - 1.0).collect();
    let talkbox_vowel = |artic: ArticPatch, label: &str| {
        let mut e = Engine::new(fs);
        e.set_artic(&artic, Some(true));
        e.set_source(&SourcePatch { voiced: Some(false), pressure: Some(5.0), talkbox: Some(1.0), ..Default::default() });
        e.set_gate(1.0);
        let mut out = vec![0.0f32; n];
        e.render_with_carrier(&mut out, Some(&carrier));
        assert!(out.iter().all(|x| x.is_finite()));
        let tail = &out[6000..];
        assert!(rms(tail) > 0.005, "talkbox vowel {label} should be clearly audible");
        let f1_band = band_power(tail, fs, 550.0, 1050.0, 16);
        let f2_hi = band_power(tail, fs, 1900.0, 3100.0, 20);
        f2_hi / f1_band.max(1e-24)
    };
    let vt = &chimera::phonetics::planner::vowel_table()["male"];
    let ratio_i = talkbox_vowel(vt["i"].artic, "/i/");
    let ratio_a = talkbox_vowel(vt["ɑ"].artic, "/ɑ/");
    assert!(
        ratio_i > ratio_a * 3.0,
        "Sidechain Talkbox must filter external carrier through articulating 3D vowel formants: /i/={ratio_i:.4} vs /ɑ/={ratio_a:.4}"
    );

    // 4. Zero heap allocations across all Wave B engine parameters & carrier injection
    let mut e = Engine::new(48000.0);
    e.set_gate(1.0);
    let mut buf = [0.0f32; 256];
    let c_sub = &carrier[..256];
    e.render_with_carrier(&mut buf, Some(c_sub));
    let before = ALLOC_COUNT.with(|c| c.get());
    for gm in 0..=4u8 {
        for rt in 0..=2u8 {
            e.set_source(&SourcePatch {
                glottis_model: Some(gm),
                resonance_tuning: Some(rt),
                syrinx_interval: Some(-5.0 + 3.0 * gm as f64),
                talkbox: Some(if gm % 2 == 0 { 0.7 } else { 0.0 }),
                ..Default::default()
            });
            e.render_with_carrier(&mut buf, Some(c_sub));
            assert!(buf.iter().all(|x| x.is_finite()));
        }
    }
    let after = ALLOC_COUNT.with(|c| c.get());
    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 0));
}

#[test]
fn wave_c_growl_modes_asymmetry_sygyt_gas_walls_ingressive_dna_and_wakita_work() {
    let fs = 48000.0;
    let render_src = |patch: SourcePatch, carrier: Option<&[f32]>, dur_s: f64| {
        let mut e = Engine::new(fs);
        e.set_source(&patch);
        e.set_gate(1.0);
        let n = (fs * dur_s) as usize;
        let mut out = vec![0.0f32; n];
        for (i, ch) in out.chunks_mut(128).enumerate() {
            let sub = carrier.map(|c| {
                let s = i * 128;
                &c[s.min(c.len())..(s + ch.len()).min(c.len())]
            });
            e.render_with_carrier(ch, sub);
        }
        assert!(out.iter().all(|x| x.is_finite()), "non-finite sample produced");
        assert_eq!(e.voice().denormal_states(), 0, "denormal states detected");
        (out, e)
    };

    // 1. All 4 growl regimes + Riemann shock + asymmetry produce distinct, finite, audible output
    for gm in 0..=3u8 {
        let (out, _) = render_src(
            SourcePatch {
                f0: Some(140.0),
                pressure: Some(12.0),
                glottis_model: Some(2),
                growl: Some(0.85),
                growl_mode: Some(gm),
                asymmetry: Some(0.45),
                ..Default::default()
            },
            None,
            0.35,
        );
        assert!(rms(&out[4000..]) > 0.01, "growl_mode={gm} must be clearly audible");
    }

    // 2. Tuvan Sygyt overtone laser lock focuses 1.1-3.0 kHz harmonic energy
    let (plain, _) = render_src(SourcePatch { f0: Some(130.0), pressure: Some(9.0), ..Default::default() }, None, 0.40);
    let (sygyt, _) = render_src(
        SourcePatch { f0: Some(130.0), pressure: Some(9.0), overtone_focus: Some(0.85), ..Default::default() },
        None,
        0.40,
    );
    let p_whistle_plain = band_power(&plain[6000..], fs, 1100.0, 2900.0, 24) / rms(&plain[6000..]).powi(2).max(1e-12);
    let p_whistle_sygyt = band_power(&sygyt[6000..], fs, 1100.0, 2900.0, 24) / rms(&sygyt[6000..]).powi(2).max(1e-12);
    assert!(
        p_whistle_sygyt > p_whistle_plain * 1.15,
        "Sygyt overtone lock must concentrate 1.1-2.9 kHz focus: plain={p_whistle_plain:.4} vs sygyt={p_whistle_sygyt:.4}"
    );

    // 3. Atmosphere gas (SF6 vs Heliox) & all 4 wall materials + Ingressive + Voice DNA stay stable across bodies & rates
    for &rate in &[32000.0, 48000.0, 96000.0] {
        for body in [BodyMix::MALE, BodyMix::FEMALE, BodyMix::CHILD] {
            let mut e = Engine::new(rate);
            e.set_body(body);
            e.set_gate(1.0);
            let mut buf = vec![0.0f32; 2048];
            for (atmo, mat, ing, dna) in [(-1.0, 1u8, 0u8, 0.9), (1.0, 3u8, 1u8, -0.9)] {
                e.set_source(&SourcePatch {
                    f0: Some(180.0),
                    pressure: Some(10.0),
                    glottis_model: Some(2),
                    growl: Some(0.7),
                    growl_mode: Some(3),
                    atmosphere: Some(atmo),
                    wall_material: Some(mat),
                    ingressive: Some(ing),
                    voice_dna: Some(dna),
                    ..Default::default()
                });
                e.render(&mut buf);
                assert!(buf.iter().all(|x| x.is_finite()), "unstable at rate={rate}, atmo={atmo}, mat={mat}, ing={ing}");
            }
        }
    }

    // 4. Wakita '73 sidechain mouth puppeteer reacts to external /a/-like vs /i/-like sidechain signal
    let n = 16000usize;
    let sc_low: Vec<f32> = (0..n).map(|i| 0.4 * (2.0 * std::f64::consts::PI * 520.0 * i as f64 / fs).sin() as f32).collect();
    let sc_hi: Vec<f32> = (0..n).map(|i| 0.4 * (2.0 * std::f64::consts::PI * 2200.0 * i as f64 / fs).sin() as f32).collect();
    let (_, e_low) = render_src(SourcePatch { shadow_puppet: Some(1.0), ..Default::default() }, Some(&sc_low), n as f64 / fs);
    let (_, e_hi) = render_src(SourcePatch { shadow_puppet: Some(1.0), ..Default::default() }, Some(&sc_hi), n as f64 / fs);
    assert!(
        e_hi.voice().artic.effective.tb_x > e_low.voice().artic.effective.tb_x + 0.15,
        "Wakita puppeteer must front tongue body for 2.2 kHz vs 520 Hz sidechain: low={:.3}, hi={:.3}",
        e_low.voice().artic.effective.tb_x,
        e_hi.voice().artic.effective.tb_x
    );

    // 5. Zero heap allocations across all Wave C parameters
    let mut e = Engine::new(fs);
    e.set_gate(1.0);
    let mut buf = [0.0f32; 256];
    e.render_with_carrier(&mut buf, Some(&sc_low[..256]));
    let before = ALLOC_COUNT.with(|c| c.get());
    for i in 0..4u8 {
        e.set_source(&SourcePatch {
            growl: Some(0.8),
            growl_mode: Some(i),
            asymmetry: Some(0.25 * i as f64),
            overtone_focus: Some(0.25 * i as f64),
            atmosphere: Some(-1.0 + 0.65 * i as f64),
            wall_material: Some(i),
            ingressive: Some(i % 2),
            voice_dna: Some(-0.8 + 0.5 * i as f64),
            shadow_puppet: Some(1.0),
            ..Default::default()
        });
        e.render_with_carrier(&mut buf, Some(&sc_hi[..256]));
    }
    let after = ALLOC_COUNT.with(|c| c.get());
    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 0));
}
