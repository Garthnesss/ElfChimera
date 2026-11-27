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

## Milestone 2 — True Task-Dynamics, Belting & Voiced-Obstruent Aerodynamics
- [ ] **Haskins Task-Dynamics (`Saltzman & Munhall 1989`)**: Optional Tract-Variable Jacobian pseudoinverse solver (`LA`, `TTCD`, `TTCL`, `TBCD`) for context-invariant consonant closures across extreme vowel postures.
- [ ] **Oropharyngeal Narrowing ("True Twang" / Belting)**: Dedicated pharyngeal-constrictor articulator raising `/a/` $F_1$ ceiling above `1050 Hz` (`F1 ≈ 2f0` belting up to D5) while renaming epilarynx consistently to `Ring`.
- [ ] **Active Supraglottal Expansion (`Rothenberg 1968`)**: Active pharyngeal/laryngeal cavity expansion during voiced stops and affricates (`/b, d, g, dʒ/`) for lush, natural voice bars and crisp bursts.

## Milestone 3 — Producer Workflow & Multi-Voice Extensions
- [ ] **Sing Lookahead (PDC Toggle)**: Optional ~120 ms reported plugin latency in Sing mode so onset consonants land *before* the beat and vowels lock to Ableton's grid.
- [ ] **Deterministic Idle Sleep**: Put silent voices to sleep at 0% CPU while keeping clock/phase deterministic.
- [ ] **Garth's Upcoming ElfChimera Ideas**: Custom vocal/creature morphing, MIDI expression extensions, and integration hooks.
