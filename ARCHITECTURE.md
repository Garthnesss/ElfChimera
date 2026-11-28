# ElfChimera — Architecture

## Big Picture

ElfChimera is a real-time articulatory physical-modeling voice synthesizer built around a single pure-Rust simulation crate (`crates/chimera`) shared identically across native DAW plugins (`CLAP`, `VST3`, `AUv2`), a freestanding WebAssembly `AudioWorklet`, and a headless CLI/benchmark suite.

```
crates/
  ├─ chimera/          — Pure Rust acoustic & articulatory engine (no I/O, zero render allocs)
  │   ├─ airway/       — Branched staggered-grid FDTD network (`network.rs`) + chain-matrix oracle (`frequency.rs`)
  │   │                  + Kirchhoff–Sondhi √ω diffusive visco-thermal boundary layer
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
| `glottis_model: GlottisModel` | `v[12]` | `glottis_model` | `0` Stock · `1` Fant LF '85 · `2` Two-Mass '72 · `3` Syrinx '01 · `4` Brass Reed '65 |
| `loss_model: LossModel` | `v[13]` | `loss_model` | `0` Stock (700 Hz) · `1` Kirchhoff '87 ($\sqrt{\omega}$ Visco-Thermal) |
| `fricative_model: FricativeModel` | `v[14]` | `fricative_model` | `0` Stock · `1` Shadle '85 (Sublingual + Baffle + Wall-Jet + 4-Pole) |
| `resonance_tuning: ResonanceTuning` | `v[15]` | `res_tuning` | `0` Off · `1` Sundberg '75 · `2` Haskins '89 (Synergy + Rothenberg Stop Expansion) |
| `growl_mode` / `asymmetry` / `overtone_focus` | `v[23..=25]` | `growl_mode`, `asymmetry`, `overtone_focus` | `0..=3` Growl Mode · `0..1` Fold Asymmetry · `0..1` Sygyt Overtone |
| `atmosphere` / `wall_material` / `ingressive` / `voice_dna` / `shadow_puppet` | `v[26..=30]` | `atmosphere`, `wall_material`, `ingressive`, `voice_dna`, `shadow_puppet` | `-1..+1` Gas · `0..=3` Walls · `0..=1` Airflow · `-1..+1` DNA · `0..1` Puppet |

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
- **Ventricular Subharmonic Valve (`growl`) & Oropharyngeal Belt (`belt`)**: `sources/ventricular.rs` models a 1-DOF nonlinear mucosal false-fold valve tuned near $0.5 f_0$ in tandem with the glottal orifice (*Titze 1994; Bailly et al. 2010*), feeding intraventricular pressure back into `TwoMassGlottis` for $f_0/2$ subharmonics and rock/blues growl. `belt` narrows the lower/mid pharynx while flaring mouth aperture (*Titze & Worley 2009*) to push $F_1$ toward $2 f_0$.
- **3-Port Radiation & Pre-Beat Sing PDC (`throat_mic`, `studio_mic`, `stereo_width`, `sing_pdc`)**: `AirwayNetwork` tracks differentiated acoustic radiation separately across lips, nostrils, and throat/cheek walls (`out_wall` blended via `throat_mic`). In `chimera-plugin`, `sing_pdc` reports `180 ms` PDC latency in `Sing` mode (matching `BEAT_LATENCY`) and aligns each syllable's vowel start (`timing.last.0`) onto the host grid during transport playback; `studio_mic` and 100% mono-compatible mid/side head-baffle `stereo_width` provide mix-ready stereo staging across all modes.

### 6. Wave B Extensions: Multi-Throat Polyphony, Physical Talkbox, Hybrid Valves & Bestiary in DAW
- **Multi-Throat Ensemble (`ensemble`, `ensemble_spread` in `chimera-plugin/src/core.rs`)**: Pre-allocates 3 auxiliary `Engine` + `Singer` throats alongside the primary voice (`0 = Solo`, `1 = Doubler` L/R double-tracker with uncorrelated biological PRNG/drift seeds + ±3.2% tract/pharynx detune + 14 ms onset stagger, `2 = SATB Choir` 4-voice Bass/Tenor/Alto/Soprano polyphony with a 65 ms chord window so simultaneous MIDI chord notes share a single lyric syllable, plus per-voice MPE pitch bend). Idle choir throats bypass FDTD rendering.
- **Sidechain Physical Talkbox (`talkbox` + `"Talkbox Sidechain"` aux bus)**: Exposes optional 2-ch/1-ch auxiliary sidechain `AudioIOLayout`s first in `chimera-plugin/src/lib.rs` (keeping `main_input_channels: None` so VST3/CLAP/AUv2 classify `ElfChimera` as a `0-in / 2-out` instrument while advertising the optional `"Talkbox Sidechain"` bus to Ableton Live and passing `auval` `[0, 2] [2, 2]`) and injects external audio (linearly interpolated across oversampled FDTD substeps through a 1.15 kHz phenolic horn filter) as an acoustic volume-velocity source `ext_flow` at the lower pharynx while attenuating vocal-fold vibration. Falls back smoothly to an internal band-limited PolyBLEP sawtooth carrier when no sidechain signal is patched.
- **Hybrid Creature Valves (`Syrinx`, `BrassReed`) & Cumulative `Haskins89` Dynamics**: `GlottisModel::Syrinx` drives the human glottal port from two independent Gardner–Mindlin labial oscillators (`syrinx_interval` `-12..+12 st`); `GlottisModel::BrassReed` mounts an outward-striking `LipReed` embouchure whose mass-compliance scales across registers to lock onto human vowel formants; `ResonanceTuning::Haskins89` (`2`) builds cumulatively on top of `Sundberg75` (`1`, jaw-tongue carriage + high-note $F_1 \ge f_0$ jaw/lip opening), adding Saltzman–Munhall jaw/lip/coronal synergy and Rothenberg (1968) active voiced-stop tongue-root advancement + larynx lowering (`obstruent_exp`).
- **Zero-Allocation `Mode::Bestiary` in DAW**: `PreparedCreature` builds `CreatureVoice` and double-buffered `CreatureTelemetry` on the main thread, swapping them into `Core` and `/ctele` with `(0, 0)` audio-thread allocations/deallocations.

### 7. Wave C Extensions: 4-Regime Supraglottic Distortion, Asymmetry, Sygyt, Gas/Wall Physics, Ingressive & Wakita '73 Puppeteer
- **4-Regime Supraglottic Distortion (`sources/ventricular.rs`, `airway/network.rs`)**: `VentricularValve::step` supports `Kargyraa '01` ($f_0/2$ & $f_0/3$ false-fold lock + mucosal slap), `Aryepiglottic '04` (pitch-independent ~68 Hz fleshy sphincter + pulsed `Re²` jet roar injected into `pharynx.branch(1)`), `Bifurcation '95` (logistic-attractor chaos + left/right fold asymmetry), and `FryScream '96` (tight supraglottic scream dipole + asymmetric Riemann rarefaction wave steepening on `p < 0` in `AirwayNetwork::step`, strictly preserving local Courant stability).
- **Left–Right Fold Asymmetry (`asymmetry`) & *Sygyt* Overtone Lock (`overtone_focus`)**: `TwoMassGlottis` and `ParametricGlottis` split into independent left/right coupled oscillators (`alpha = 1 - 0.52 * asym`) sweeping `1:1 → 2:3 → biphonation → chaos`; `overtone_focus` locks tongue-body arch + open sublingual cavity onto $6 f_0 \dots 15 f_0$ while cutting viscous damping by `55%`.
- **Atmosphere Gas (`atmosphere`), Wall Material (`wall_material`), Ingressive (`ingressive`) & Voice DNA (`voice_dna`)**: `AirwayNetwork` scales $\rho_{\text{eff}}$, Courant-safe $c_{\text{eff}} \le c_0$, radiation inertance, and per-node 2nd-order wall `(mass, resistance, stiffness, wall_rad)` across `Flesh`, `BullfrogSac`, `CarvedBone`, and `BronzeCyborg`; `ingressive > 0` negates `p_lung` and reverses Pelorson flow-separation order (`a2 -> a1`); `voice_dna` co-varies tract/pharynx warp, larynx height, `4.4 Hz` tremor, chink, and asymmetry.
- **Wakita '73 Live Sidechain Mouth Puppeteer (`voice/wakita.rs`, `shadow_puppet`)**: Zero-allocation pre-emphasized autocorrelation + 8-order Levinson–Durbin PARCOR + 3-band spectral envelope follower mapping `"Talkbox Sidechain"` audio onto `jaw`, `tb_x`, `tb_y`, `lip_ap`, `lip_width`, `tt_x`, `tt_y`, abduction, and breath gate.

## Real-Time & Determinism Contract
- **Zero audio-thread allocations**: All Two-Mass state, diffusive boundary-layer states, 4-pole filter states, and sublingual tube nodes are preallocated at `HumanAirway::new` / `HumanVoice::new`. Switching physics models in real time flips enum branches and smooths filter states without allocating or rebuilding the airway.
- **Denormal protection**: All new state variables participate in `flush_tiny()` (`|x| < 1e-30 → 0.0`).
