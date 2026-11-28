# ElfChimera — Architecture

## Big Picture

ElfChimera is a real-time articulatory physical-modeling voice synthesizer built around a single pure-Rust simulation crate (`crates/chimera`) shared identically across native DAW plugins (`CLAP`, `VST3`, `AUv2`), a freestanding WebAssembly `AudioWorklet`, and a headless CLI/benchmark suite.

```
crates/
  ├─ chimera/          — Pure Rust acoustic & articulatory engine (no I/O, zero render allocs)
  │   ├─ airway/       — Branched staggered-grid FDTD network (`network.rs`) + chain-matrix oracle (`frequency.rs`)
  │   │                  + Kirchhoff–Sondhi-style visco-thermal boundary layer (one-pole √ω approximation)
  │   ├─ sources/      — `glottis.rs` (Stock Cosine + Fant LF '85), `two_mass.rs` (Ishizaka–Flanagan '72 /
  │   │                  Pelorson '94 / Story–Titze '95 self-oscillating vocal folds), `syrinx.rs`, `valves.rs`
  │   ├─ anatomy/      — 2D midsagittal vocal tract (`human.rs`), incisor baffle, Maeda jaw-tongue coupling
  │   ├─ voice/        — `human_airway.rs` (piriform + dynamic Shadle sublingual side-branch + 3-regime
  │   │                  aeroacoustic dipoles), `human_voice.rs` (control loop + Sundberg F1≥f0 tuning)
  │   ├─ control/      — Articulatory Phonology `GestureScore` + Task-Dynamics `ArticulatorBank` + live `Singer`
  │   └─ phonetics/    — Multilingual G2P/front ends (EN, KO, JA, ZH, RU, TR, IPA), durations, song/speech planners
  ├─ chimera-wasm/     — Zero-import C-ABI (`wasm32-unknown-unknown`) bridging audio worklet + JSON UI catalog
  ├─ chimera-plugin/   — `ElfChimera` macOS/Win/Linux plugin (`nih-plug` + `clap-wrapper` + `wry` WKWebView)
  └─ chimera-cli/      — Headless WAV renderer, vowel/consonant calibrator, and CSD/TSP acoustic judges

src/                   — TypeScript + React vector-display UI (shared between browser app and plugin WKWebView)
  ├─ wasm/             — Typed facade over `chimera.wasm` (`types.ts`, `engine.ts`, `wire.ts`)
  ├─ worklet/          — Browser `AudioWorkletProcessor` (`processor.ts`)
  ├─ audio/            — `AudioEngine.ts` + `pluginBridge.ts` (`SOURCE_PARAMS` two-way host automation sync)
  └─ ui/               — Zustand stores (`store.ts`, `pluginState.ts`) + vector screens (`VoiceControls.tsx`, `SingPanel.tsx`)
```

## Selectable Physics Architecture

All four physics selectors live on `VoiceSource` (`crates/chimera/src/voice/human_voice.rs` and `src/wasm/types.ts`) with `#[serde(default)]` defaulting to `0` (`Stock`), preserving bit-exact backwards compatibility with all upstream golden tests:

| Field (`VoiceSource`) | WASM `values[]` | Plugin Param ID | Choices |
|---|---|---|---|
| `glottis_model: GlottisModel` | `v[12]` | `glottis_model` | `0` Stock Cosine · `1` Fant LF '85 · `2` Two-Mass '72/'95 |
| `loss_model: LossModel` | `v[13]` | `loss_model` | `0` Stock (700 Hz) · `1` Kirchhoff '87 ($\sqrt{\omega}$ Visco-Thermal) |
| `fricative_model: FricativeModel` | `v[14]` | `fricative_model` | `0` Stock · `1` Shadle '85 (Sublingual + Baffle + Wall-Jet + 4-Pole) |
| `resonance_tuning: ResonanceTuning` | `v[15]` | `res_tuning` | `0` Off · `1` Sundberg '75 (Jaw-Coupled + High-Note $F_1 \ge f_0$) |

### 1. Glottal Models (`sources/glottis.rs` & `sources/two_mass.rs`)
- **Stock (`GlottisModel::Stock`)**: Raised-cosine opening + cosine/half-cosine closure blend.
- **Fant LF '85 (`GlottisModel::FantLf`)**:
  - Opening & closing follow a Rosenberg-C / LF pulse terminated by an exponential return phase of duration $T_a$ (`return_quotient` $R_a = T_a / T_0$ scaled by `1 - closure_sharpness` and effort), introducing the classic $-6\text{ dB/oct}$ extra spectral-tilt pole at $F_a = \frac{1}{2\pi T_a}$ without collapsing glottal closure.
  - Pitch-aware open quotient $O_q(f_0)$ prevents the unnatural $+14\text{ dB}$ high-note $H_1 - H_2$ blow-up seen in the stock pulse.
- **Two-Mass '72/'95 (`GlottisModel::TwoMass`)**:
  - Lower mass $m_1$ (body-cover transition) and upper mass $m_2$ (mucosal cover edge) per fold with thickness $d_1, d_2$, nonlinear tissue springs $k_i (1 + \eta x_i^2)$, collision stiffness $3 k_i$ with critical contact damping during closure, and mucosal phase coupling $k_c (x_1 - x_2)$.
  - **Pelorson et al. (1994)** smooth mobile flow separation between $a_1$ and $a_2$ avoids discontinuous Bernoulli switching clicks.
  - **Exact MIDI Pitch Tracking**: Tension factor $Q$ scales $k_1, k_2, k_c \propto Q$ and $m_1, m_2 \propto 1/Q$ (Ishizaka & Flanagan 1972) plus a gentle instantaneous phase-rate lock so self-oscillation stays rock-solid on concert pitch in Ableton Live while preserving subglottal/supraglottal acoustic loading, natural post-stop phonation onset, and high-pitch falsetto thinning.

### 2. Kirchhoff–Sondhi $\sqrt{\omega}$ Visco-Thermal Boundary Layer (`airway/network.rs`)
- **Viscous Diffusive Pole**: Augments each branch's DC/low-frequency viscous resistance with a passive high-frequency Foster RL shelf ($f_c \approx 2.8\text{ kHz}$), matching $\sqrt{\omega}$ boundary-layer growth across the 1–12 kHz sibilant and harmonic range without altering steady DC aerodynamics.
- **Thermal Conduction Shunt $G_t(\omega)$**: Adds Kirchhoff's adiabatic-to-isothermal wall heat-conduction loss $(\gamma - 1) \frac{S \Delta x}{\rho c^2} \sqrt{\frac{\kappa \omega}{2 \rho c_p}}$ coupled through a band-passed node state so DC oral stop pressure never leaks, while closed-glottis $B_1, B_2$ gain realistic thermal damping.

### 3. Shadle '85 Fricative & Sublingual Cavity Model (`anatomy/human.rs`, `voice/human_airway.rs`, `airway/network.rs`)
- **Sublingual Side-Branch Tube**: A 2-node closed side-branch tube (`sublingual`) connected just behind the lower incisors in `HumanAirway`. In `Stock` mode its entrance port stays sealed (`area = 0`, zero acoustic effect); in `Shadle85` mode its port area and effective volume open smoothly as the tongue tip/blade elevates behind the alveolar/postalveolar ridge (`tt_y`, `tt_x`), introducing the natural 2.5–3.5 kHz sublingual resonance/zero pair that makes `/ʃ, tʃ, dʒ/` cut through vowels.
- **Incisor Crown Baffle**: Models the upper/lower incisor overlap at `teeth_x` as a narrow dental aperture (`area_law` dental constriction) when `Shadle85` is active.
- **Three-Regime Dipole & 4-Pole Jet Filter**: Distinguishes incisor obstacle sibilants (`/s, z, ʃ, ʒ`), curved-palate/pharynx grazing wall-jets (`[ç, x, χ]`, boosting dorsal constrictions that miss the teeth), and lip/blade spoilers (`/f, v, θ/`), filtered with a 4-pole ($-24\text{ dB/oct}$) cascade above the Strouhal cutoff.

### 4. Sundberg–Maeda Resonance Tuning (`anatomy/human.rs`, `voice/human_voice.rs`)
- Couples jaw rotation $\phi$ partially into tongue-body carriage relative to neutral jaw opening, and on high sung/played pitches ($f_0 > 240\text{ Hz}$) smoothly opens jaw and lip aperture when $f_0$ approaches $F_1$ (**Sundberg 1975**), keeping soprano/belted notes full and resonant.

### 5. Wave A Extensions: Anatomy Warp, Supraglottic Growl/Belt & Studio Producer Rig
- **Decoupled Anatomy Warp (`tract_scale`, `pharynx_warp`)**: Scales acoustic tube lengths (`pharynx`, `oral`, `nasal`, `piriform`) independently of glottal fold mass/pitch while clamping each tube floor at `n * dx_stable` to preserve the FDTD Courant condition across `32–192 kHz`. `pharynx_warp` non-uniformly tilts the pharynx-to-oral length ratio for independent $F_2/F_3$ speaker-character morphing.
- **Ventricular Subharmonic Valve (`growl`) & Oropharyngeal Belt (`belt`)**: `sources/ventricular.rs` models a 1-DOF nonlinear mucosal false-fold valve tuned near $0.5 f_0$ in tandem with the glottal orifice (*Titze 1994; Bailly et al. 2010*), feeding intraventricular pressure back onto the glottis. Its natural frequency is set to $f_0/2$ directly, so the subharmonic is tuned by design rather than emerging from the coupling and rock/blues growl. `belt` narrows the lower/mid pharynx while flaring mouth aperture (*Titze & Worley 2009*) to push $F_1$ toward $2 f_0$.
- **3-Port Radiation & Pre-Beat Sing PDC (`throat_mic`, `studio_mic`, `stereo_width`, `sing_pdc`)**: `AirwayNetwork` tracks differentiated acoustic radiation separately across lips, nostrils, and throat/cheek walls (`out_wall` blended via `throat_mic`). In `chimera-plugin`, `sing_pdc` reports `180 ms` PDC latency in `Sing` mode (matching `BEAT_LATENCY`) and aligns each syllable's vowel start (`timing.last.0`) onto the host grid during transport playback (the host still delays the track by 180 ms, so keys played live during playback arrive late; turn it off for live performance); `studio_mic` and 100% mono-compatible mid/side head-baffle `stereo_width` provide mix-ready stereo staging across all modes.

## Real-Time & Determinism Contract
- **Zero audio-thread allocations**: All Two-Mass state, diffusive boundary-layer states, 4-pole filter states, and sublingual tube nodes are preallocated at `HumanAirway::new` / `HumanVoice::new`. Switching physics models in real time flips enum branches and smooths filter states without allocating or rebuilding the airway.
- **Denormal protection**: All new state variables participate in `flush_tiny()` (`|x| < 1e-30 → 0.0`).

## Accuracy notes

The classic models are approximations in the spirit of the papers they cite, not reference
implementations:

- **Kirchhoff–Sondhi loss** uses a one-pole high shelf (1.85× resistance above ~1.4 kHz) and a
  fixed-frequency thermal shunt, not a true √ω boundary layer.
- **Shadle '85** uses hand-fitted constants (Strouhal factor 1.12, efficiency 1.32, wall-jet 1.85)
  that haven't been through the hill-climb judges yet.
- **Two-Mass** pitch comes from a tension servo; at maximum breath (~20+ cmH2O) the highest
  female and child notes can still turn chaotic. `physics_models.rs` checks 82 Hz–C6 at 7.2 and
  14 cmH2O (pitch within 30 cents, level within 6 dB of Stock).
- **Growl** sets the false folds' natural frequency to f0/2 directly.

