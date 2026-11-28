//! Wakita (1973) live sidechain "Mouth Puppeteer": zero-allocation PARCOR / formant-balance
//! tracker that maps incoming DAW sidechain audio onto human vocal-tract articulators (`jaw`,
//! `tb_x`, `tb_y`, `lip_ap`, `lip_width`, `tt_x`, `tt_y`), glottal abduction, and breath gate.
//!
//! Real time: scalar & fixed-size array state only, zero heap allocations, denormal-safe.

use crate::airway::network::{is_denormal, tiny};
use crate::math::{PI, clamp, exp, ln, smoothstep};

/// Articulatory puppet pose extracted from live sidechain audio.
#[derive(Clone, Copy, Debug, Default)]
pub struct PuppetPose {
    pub active: f64,
    pub jaw: f64,
    pub tb_x: f64,
    pub tb_y: f64,
    pub lip_ap: f64,
    pub lip_width: f64,
    pub tt_x: f64,
    pub tt_y: f64,
    pub abduction: f64,
    pub gate: f64,
}

#[derive(Clone, Debug)]
pub struct WakitaFollower {
    stride: usize,
    stride_cnt: usize,
    ring: [f64; 9],
    ring_pos: usize,
    r: [f64; 9],
    prev_x: f64,
    r_decay: f64,
    rms_env: f64,
    rms_att: f64,
    rms_rel: f64,
    lp_low: f64,
    lp_mid: f64,
    hp_sib: f64,
    c_low: f64,
    c_mid: f64,
    c_sib: f64,
    e_low: f64,
    e_mid: f64,
    e_sib: f64,
    e_coef: f64,
    jaw_sm: f64,
    tbx_sm: f64,
    tby_sm: f64,
    lip_sm: f64,
    lipw_sm: f64,
    sib_sm: f64,
    gate_sm: f64,
}

impl WakitaFollower {
    pub fn new(fs_out: f64) -> Self {
        // Decimate autocorrelation lags to ~14–16 kHz so 8 PARCOR tubes span ~0.5 ms
        let stride = (fs_out / 15000.0).round().max(1.0) as usize;
        let fs_ac = fs_out / stride as f64;
        WakitaFollower {
            stride,
            stride_cnt: 0,
            ring: [0.0; 9],
            ring_pos: 0,
            r: [0.0; 9],
            prev_x: 0.0,
            r_decay: exp(-1.0 / (0.018 * fs_ac)),
            rms_env: 0.0,
            rms_att: 1.0 - exp(-1.0 / (0.005 * fs_out)),
            rms_rel: 1.0 - exp(-1.0 / (0.035 * fs_out)),
            lp_low: 0.0,
            lp_mid: 0.0,
            hp_sib: 0.0,
            c_low: 1.0 - exp(-2.0 * PI * 850.0 / fs_out),
            c_mid: 1.0 - exp(-2.0 * PI * 2800.0 / fs_out),
            c_sib: exp(-2.0 * PI * 3600.0 / fs_out),
            e_low: 0.0,
            e_mid: 0.0,
            e_sib: 0.0,
            e_coef: 1.0 - exp(-1.0 / (0.012 * fs_out)),
            jaw_sm: 0.65,
            tbx_sm: 2.9,
            tby_sm: 6.9,
            lip_sm: 0.65,
            lipw_sm: 0.5,
            sib_sm: 0.0,
            gate_sm: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.stride_cnt = 0;
        self.ring = [0.0; 9];
        self.ring_pos = 0;
        self.r = [0.0; 9];
        self.prev_x = 0.0;
        self.rms_env = 0.0;
        self.lp_low = 0.0;
        self.lp_mid = 0.0;
        self.hp_sib = 0.0;
        self.e_low = 0.0;
        self.e_mid = 0.0;
        self.e_sib = 0.0;
        self.jaw_sm = 0.65;
        self.tbx_sm = 2.9;
        self.tby_sm = 6.9;
        self.lip_sm = 0.65;
        self.lipw_sm = 0.5;
        self.sib_sm = 0.0;
        self.gate_sm = 0.0;
    }

    /// Push one output-rate external sidechain sample (`-1..1`).
    #[inline]
    pub fn push_sample(&mut self, x: f64) {
        let ax = x.abs();
        let rc = if ax > self.rms_env { self.rms_att } else { self.rms_rel };
        self.rms_env += rc * (ax - self.rms_env);

        // 3-band spectral envelope (F1 low < 850 Hz, F2 mid 850..2800 Hz, sibilance > 3600 Hz)
        self.lp_low += self.c_low * (x - self.lp_low);
        self.lp_mid += self.c_mid * (x - self.lp_mid);
        let mid_band = self.lp_mid - self.lp_low;
        self.hp_sib = self.c_sib * (self.hp_sib + x - self.prev_x);
        let ec = self.e_coef;
        self.e_low += ec * (self.lp_low * self.lp_low - self.e_low);
        self.e_mid += ec * (mid_band * mid_band - self.e_mid);
        self.e_sib += ec * (self.hp_sib * self.hp_sib - self.e_sib);

        let xp = x - 0.92 * self.prev_x;
        self.prev_x = x;

        self.stride_cnt += 1;
        if self.stride_cnt >= self.stride {
            self.stride_cnt = 0;
            self.ring[self.ring_pos] = xp;
            let d = self.r_decay;
            let one_m_d = 1.0 - d;
            for lag in 0..9 {
                let j = (self.ring_pos + 9 - lag) % 9;
                self.r[lag] = d * self.r[lag] + one_m_d * (xp * self.ring[j]);
            }
            self.ring_pos = (self.ring_pos + 1) % 9;
        }
    }

    /// Solve 8-order Levinson–Durbin PARCOR reflection coefficients and map to smoothed vocal-tract pose.
    pub fn solve(&mut self, dt: f64) -> Option<PuppetPose> {
        let active = smoothstep(3e-4, 2.5e-3, self.rms_env);
        if active <= 1e-4 || self.r[0] <= 1e-12 {
            self.gate_sm *= exp(-dt / 0.04);
            return None;
        }

        // Levinson–Durbin on stack (order 8, zero heap allocations)
        let mut a = [0.0f64; 9];
        let mut a_prev = [0.0f64; 9];
        let mut k_ref = [0.0f64; 8];
        let mut err = self.r[0];
        for i in 1..=8 {
            let mut acc = self.r[i];
            for j in 1..i {
                acc += a_prev[j] * self.r[i - j];
            }
            let ki = if err > 1e-12 { clamp(-acc / err, -0.96, 0.96) } else { 0.0 };
            k_ref[i - 1] = ki;
            a[i] = ki;
            for j in 1..i {
                a[j] = a_prev[j] + ki * a_prev[i - j];
            }
            a_prev[1..=i].copy_from_slice(&a[1..=i]);
            err *= 1.0 - ki * ki;
            if err <= 1e-12 {
                break;
            }
        }

        // Wakita (1973) area ratio A_{m+1}/A_m = (1 - k_m)/(1 + k_m) -> log-area ratios across
        // posterior (pharynx/dorsum) vs. anterior (oral/lips) sections, fused with F1/F2 band balance.
        let lar = |k: f64| -> f64 {
            let k = clamp(k, -0.95, 0.95);
            ln((1.0 - k) / (1.0 + k))
        };
        let lar_back = 0.5 * (lar(k_ref[0]) + lar(k_ref[1]));
        let lar_mid = 0.5 * (lar(k_ref[2]) + lar(k_ref[3]));
        let lar_front = 0.5 * (lar(k_ref[4]) + lar(k_ref[5]));

        let tot_voiced = self.e_low + self.e_mid + 1e-12;
        let low_ratio = clamp(self.e_low / tot_voiced, 0.0, 1.0);
        let mid_ratio = clamp(self.e_mid / tot_voiced, 0.0, 1.0);
        let sib_ratio = clamp(self.e_sib / (tot_voiced + self.e_sib + 1e-12), 0.0, 1.0);

        let loud = smoothstep(0.002, 0.06, self.rms_env);
        let jaw_tgt = clamp(0.32 + 1.32 * loud * (0.55 + 0.45 * low_ratio) + 0.14 * lar_front, 0.18, 1.85);
        let tbx_tgt = clamp(2.85 + 1.15 * (mid_ratio - low_ratio) - 0.35 * lar_mid, 1.45, 4.35);
        let tby_tgt = clamp(6.65 + 1.10 * (mid_ratio - 0.35 * low_ratio) - 0.25 * lar_back, 5.45, 8.20);
        let lip_tgt = clamp(0.30 + 1.15 * loud + 0.16 * lar_front - 0.35 * sib_ratio, 0.12, 1.65);
        let lipw_tgt = clamp(0.45 + 0.38 * (mid_ratio - low_ratio), 0.18, 0.88);
        let sib_tgt = smoothstep(0.18, 0.55, sib_ratio);

        let alpha = 1.0 - exp(-dt / 0.018);
        self.jaw_sm += alpha * (jaw_tgt - self.jaw_sm);
        self.tbx_sm += alpha * (tbx_tgt - self.tbx_sm);
        self.tby_sm += alpha * (tby_tgt - self.tby_sm);
        self.lip_sm += alpha * (lip_tgt - self.lip_sm);
        self.lipw_sm += alpha * (lipw_tgt - self.lipw_sm);
        self.sib_sm += alpha * (sib_tgt - self.sib_sm);
        let g_tgt = clamp(0.35 + 0.75 * loud, 0.0, 1.15);
        self.gate_sm += (1.0 - exp(-dt / 0.012)) * (g_tgt - self.gate_sm);

        let tt_x = 5.6 + 0.75 * self.sib_sm;
        let tt_y = 6.9 + 1.85 * self.sib_sm;
        let abduction = 0.22 * self.sib_sm;

        Some(PuppetPose {
            active,
            jaw: self.jaw_sm,
            tb_x: self.tbx_sm,
            tb_y: self.tby_sm,
            lip_ap: self.lip_sm,
            lip_width: self.lipw_sm,
            tt_x,
            tt_y,
            abduction,
            gate: self.gate_sm,
        })
    }

    pub fn denormal_states(&self) -> usize {
        self.ring
            .iter()
            .chain(self.r.iter())
            .chain([
                &self.prev_x,
                &self.rms_env,
                &self.lp_low,
                &self.lp_mid,
                &self.hp_sib,
                &self.e_low,
                &self.e_mid,
                &self.e_sib,
                &self.jaw_sm,
                &self.tbx_sm,
                &self.tby_sm,
                &self.lip_sm,
                &self.lipw_sm,
                &self.sib_sm,
                &self.gate_sm,
            ])
            .filter(|x| is_denormal(**x))
            .count()
    }

    pub fn flush_tiny(&mut self) {
        for x in self.ring.iter_mut().chain(self.r.iter_mut()) {
            tiny(x);
        }
        tiny(&mut self.prev_x);
        tiny(&mut self.rms_env);
        tiny(&mut self.lp_low);
        tiny(&mut self.lp_mid);
        tiny(&mut self.hp_sib);
        tiny(&mut self.e_low);
        tiny(&mut self.e_mid);
        tiny(&mut self.e_sib);
        tiny(&mut self.jaw_sm);
        tiny(&mut self.tbx_sm);
        tiny(&mut self.tby_sm);
        tiny(&mut self.lip_sm);
        tiny(&mut self.lipw_sm);
        tiny(&mut self.sib_sm);
        tiny(&mut self.gate_sm);
    }
}
