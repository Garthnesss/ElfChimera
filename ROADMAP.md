# ElfChimera — Roadmap

Current product & acoustic direction lives in `PROJECT_TRUTH.md` and `ARCHITECTURE.md`.

## Milestone 0 — Repo Bootstrap & Upstream Import (DONE 2026-11-26)
- [x] Clone `Garthnesss/ElfChimera` into `/Users/gerth/Projects/ElfChimera`, attach `upstream` (`jamesondh/chimera-vocal-synth`), and merge upstream history (`1beb677`).
- [x] Establish the four core project documents (`PROJECT_TRUTH.md`, `ARCHITECTURE.md`, `ROADMAP.md`, `STATUS.md`) plus `AGENTS.md`.

## Milestone 1 — Selectable 1970s–1990s Physics Suite & Ableton Plugin (`ElfChimera`) (DONE 2026-11-27)
- [x] **Plugin Identity (`ElfChimera`)**: Rebrand plugin bundle/IDs (`ElfChimera.component`, `ElfChimera.vst3`, `ElfChimera.clap`, `com.elfworks.elfchimera`, AU `ElCh` / `ElfW`) so `ElfChimera` runs side-by-side with upstream `CHIMERA` in Ableton Live.
- [x] **Physics Engine #1 — Shadle '85 Fricative & Sublingual Model**:
  - Dynamic `sublingual` side-branch cavity in `HumanAirway` gated by `FricativeModel::Shadle85` and tongue-blade elevation.
  - Incisor crown baffle narrowing the dental channel at `teeth_x`.
  - Three-regime dipole gains (incisor obstacle vs. palatal/velar grazing wall-jet vs. lip spoiler) + 4-pole ($-24\text{ dB/oct}$) Strouhal jet rolloff.
- [x] **Physics Engine #2 — Kirchhoff–Sondhi '87 Visco-Thermal Losses**:
  - Passive time-domain $\sqrt{\omega}$ high-frequency viscous branch shelf + AC-coupled thermal heat-conduction node shunt $G_t(\omega)$ in `AirwayNetwork`, gated by `LossModel::Kirchhoff87`.
- [x] **Physics Engine #3 — Glottis (`Fant LF '85` + `Two-Mass '72/'95`) & `Sundberg '75` Resonance Tuning**:
  - `GlottisModel::FantLf`: Exponential return-phase $e^{-\epsilon u}$ tail + asymmetric LF closing skew + pitch-tracking $O_q(f_0)$.
  - `GlottisModel::TwoMass`: Self-oscillating Ishizaka–Flanagan / Story–Titze two-mass vocal folds with Pelorson mobile flow separation and calibrated MIDI pitch lock.
  - `ResonanceTuning::Sundberg75`: Maeda jaw-to-tongue carriage coupling + automatic high-note $F_1 \ge f_0$ jaw/lip opening.
- [x] **Full-Stack UI & Host Automation Wiring**:
  - Wire `glottisModel`, `lossModel`, `fricativeModel`, and `resonanceTuning` across `VoiceSource` → `chimera-wasm` → `AudioWorklet` → `chimera-plugin` (`glottis_model`, `loss_model`, `fricative_model`, `res_tuning` stepped host params) → React UI (`Physics` encoder tab in `Sing` and `Play` modes).
- [x] **Verification & Live Ableton Install**:
  - All upstream `cargo test` golden & zero-allocation tests green in `Stock` mode + `physics_models` & `core` tests proving acoustic behavior, stability across sample rates (`32–96 kHz`), body-swap persistence, and zero allocations for all new physics modes.
  - `bun run test` (121 Bun tests, 26,172 assertions), `bun run typecheck`, and `auval -v aumu ElCh ElfW` (`AU VALIDATION SUCCEEDED`) green.
  - Built universal (`arm64` + `x86_64`) `ElfChimera.{clap,vst3,component}` and installed into `~/Library/Audio/Plug-Ins` alongside `CHIMERA`.

## Milestone 2 — Wave A: Anatomy Warp, Supraglottic Growl/Belt & Studio Producer Rig (DONE 2026-11-27)
- [x] **Decoupled Anatomy Warp (`tract_scale` & `pharynx_warp`)**:
  - Continuous acoustic vocal-tract length scaling (`0.65× Elf/Pixie` ↔ `1.55× Giant`) decoupled from vocal-fold pitch/mass, Courant-clamped per tube (`pharynx`, `oral`, `nasal`, `piriform`) for unconditional FDTD stability across `32–192 kHz`.
  - Non-uniform `pharynx_warp` (`0.65..1.45`) shifting pharynx-to-oral length ratio for independent $F_2/F_3$ speaker-character morphing.
- [x] **Nonlinear Supraglottic Growl / Subharmonics (`growl`) & Oropharyngeal Belting (`belt`)**:
  - Audio-rate `VentricularValve` aerodynamic oscillator (`sources/ventricular.rs`, *Titze 1988, 1994 / Bailly et al. 2010*) tuned near $f_0/2$ above the glottis, producing authentic rock/blues rasp and Tuvan *kargyraa* period-doubled subharmonics, pressure-coupled with `TwoMassGlottis`.
  - Active `belt` constrictor (*Titze & Worley 2009*) narrowing the lower pharynx while flaring spread-lip mouth horn geometry and raising larynx height so $F_1$ tracks $2f_0$ on high chest/belt notes.
- [x] **Sing Pre-Beat Vowel-on-Grid PDC (`sing_pdc`) & 3-Port Studio Mic Rig (`throat_mic`, `studio_mic`, `stereo_width`)**:
  - Optional `180 ms` DAW Plugin Delay Compensation in `Sing` mode (`sing_pdc`, matching `BEAT_LATENCY`) that measures each syllable's exact consonant-cluster duration (`timing.last.0`), squeezes long clusters proportionally when needed, and schedules onsets *before* the beat while transport runs, locking every vowel nucleus to Ableton's grid while keeping live stopped-transport playing zero-latency.
  - Separate differentiated radiation taps (`rad_lips`, `rad_nose`, `wall_rad`) in `AirwayNetwork` with `throat_mic` contact-mic sub-fundamental blend, global `studio_mic` proximity/compression across all modes, and 100% mono-compatible mid/side head-baffle `stereo_width`.
- [x] **UI & Host Automation (`Morph` & `Studio` Encoder Pages)**:
  - Exposed all Wave A controls as DAW-automatable parameters in `ChimeraParams` and on dedicated `Morph` / `Studio` / `Tone` / `Tongue` encoder pages in `Play` and `Sing` modes with zero layout regressions at `1120x800`.

## Milestone 3 — Wave B: Multi-Throat Polyphony, Physical Talkbox & Bestiary Hybrids (DONE 2026-11-28)
- [x] **Multi-Throat Stereo Doubler & 4-Voice SATB Choir (`ensemble`, `ensemble_spread`)**:
  - Dual-airway physical double-tracker (`Doubler`: independent L/R throats with reseeded jitter/shimmer/drift/turbulence, micro-staggered consonant timing, and ±3.2% tract/pharynx offset — zero comb filtering).
  - 4-voice polyphonic SATB choir allocator (`SATB Choir`: `Bass`, `Tenor`, `Alto`, `Soprano` throats driven from chords or MPE channels, with chord-aware lyric syllable sharing so simultaneous chord notes sing the same word in 4-part harmony).
- [x] **Sidechain Physical Talkbox — 1973 Heil Talk Box in FDTD (`talkbox`)**:
  - Stereo `"Talkbox Sidechain"` auxiliary audio input bus in `ElfChimera.{clap,vst3,component}` injecting external Ableton synths/guitars/drums through a phenolic horn driver into the oropharyngeal FDTD node of the articulating 3D vocal tract, with automatic band-limited PolyBLEP sawtooth fallback when unrouted.
- [x] **Bestiary in DAW & Syrinx / Brass-Reed Hybrids ("True Chimera")**:
  - Full zero-allocation `Bestiary` mode (`Songbird`, `Seal`, `Alligator`, `Elephant`) unlocked inside the DAW plugin with live `/ctele` creature airway telemetry, call triggers, and MIDI key pitch/call mapping.
  - Mounted Gardner–Mindlin dual-bronchus avian syrinx (`GlottisModel::Syrinx` + `syrinx_interval` `-12..+12 st` two-voice harmony) and Backus/Fletcher outward-striking brass/elephant embouchure (`GlottisModel::BrassReed`) inside the articulating human vocal tract.
- [x] **Haskins Task-Dynamics & Active Obstruent Expansion (`ResonanceTuning::Haskins89`)**:
  - Saltzman & Munhall (1989) inter-articulator jaw/lip & jaw/tongue constriction compensation + Rothenberg (1968) active tongue-root advancement and larynx lowering to sustain voiced-stop voice bars (`/b, d, g/`).

## Milestone 4 — Wave C: Extreme Growl/Distortion Engine & Radical FDTD Voice Transformations (DONE 2026-11-28)
- [x] **4-Regime Supraglottic & Bifurcation Growl Engine (`growl`, `growl_mode`)**: `0 = Kargyraa '01` ($f_0/2$ & $f_0/3$ false-fold lock + mucosal slap), `1 = Aryepiglottic '04` (*Sakakibara 2004 / Aaen 2024* pitch-independent ~68 Hz fleshy sphincter flap + pulsed `Re²` jet roar at `pharynx.branch(1)`), `2 = Bifurcation '95` (coupled logistic-attractor chaos), and `3 = Fry Scream '96` (tight supraglottic scream dipole + Riemann nonlinear rarefaction wave-steepening shock physics in `AirwayNetwork`).
- [x] **Left–Right Vocal-Fold Asymmetry (`asymmetry`)**: Steinecke & Herzel (1995) asymmetric left/right fold oscillator across `TwoMassGlottis` and `ParametricGlottis` (`1:1` → `2:3` rasp → biphonation → chaos).
- [x] **Tuvan *Sygyt / Khoomei* Overtone Laser Lock (`overtone_focus`)**: Harmonic $6 f_0 \dots 15 f_0$ whistle tracker merging $F_2/F_3$ with open sublingual cavity and high-Q reduced viscous damping.
- [x] **Atmosphere / Gas Physics (`atmosphere`) & Wall Material Morphing (`wall_material`)**: Continuous $\text{SF}_6$ heavy demon gas (`4.2×` density, `0.50×` sound speed) ↔ Air ↔ Heliox (`0.36×` density + Courant-clamped path-length & radiation-inertance scaling), plus per-node 2nd-order mechanical wall presets (`Flesh`, `Bullfrog Sac`, `Carved Bone`, `Bronze Cyborg`).
- [x] **Ingressive Phonation (`ingressive`) & "Voice DNA" Macro (`voice_dna`)**: Negative lung pressure (`p_lung < 0`) reverse-airflow inhalation phonation with reversed Pelorson flow-separation order, plus continuous `Pixie ↔ Stock ↔ Cave Elder` DNA co-varying tract/pharynx scale, larynx height, `4.4 Hz` elder tremor, chink breathiness, and fold asymmetry.
- [x] **Wakita '73 Live Sidechain "Mouth Puppeteer" (`shadow_puppet`)**: Zero-allocation real-time pre-emphasized autocorrelation + 8-order Levinson–Durbin PARCOR & band-energy follower (`voice/wakita.rs`) mapping incoming `"Talkbox Sidechain"` audio onto `jaw`, `tb_x`, `tb_y`, `lip_ap`, `tt_x`, `tt_y`, abduction, and breath gate.
