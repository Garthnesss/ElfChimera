# ElfChimera — Status

## 2026-11-26 — Milestone 0 Complete (Repo Bootstrap & Canonical Docs)
- Cloned `Garthnesss/ElfChimera` to `/Users/gerth/Projects/ElfChimera`, added `upstream` (`https://github.com/jamesondh/chimera-vocal-synth.git`), and merged upstream `main` (`1beb677`, merge commit `1d1648e`).
- Authored the four canonical project documents (`PROJECT_TRUTH.md`, `ARCHITECTURE.md`, `ROADMAP.md`, `STATUS.md`) plus updated `AGENTS.md` defining ElfChimera's selectable 1970s–1990s physical-modeling architecture and side-by-side Ableton plugin layout.

## 2026-11-27 — Milestone 1 Complete (Selectable Classic Physics & Ableton Live Plugin)
- Implemented all four live-selectable classic physics subsystems in `crates/chimera` (`Stock` defaults preserve 100% bit-exact upstream golden fixtures and zero audio-thread allocations):
  - **Glottis (`glottis_model`)**: `0 = Stock` · `1 = Fant LF '85` (asymmetric closing skew, exponential return tail, pitch-coordinated $O_q$) · `2 = Two-Mass '72` (`sources/two_mass.rs`: Ishizaka–Flanagan / Story–Titze two-mass mucosal-wave folds + Pelorson mobile flow separation + cycle-boundary PI tension trim).
  - **Wall Loss (`loss_model`)**: `0 = Stock` · `1 = Kirchhoff '87` (passive $\sqrt{\omega}$ high-frequency viscous branch shelf + AC-coupled wall thermal heat-conduction shunt in `AirwayNetwork`).
  - **Fricative (`fricative_model`)**: `0 = Stock` · `1 = Shadle '85` (gated dynamic `sublingual` side-branch cavity, incisor crown baffle, obstacle vs. palatal/velar wall-jet vs. lip spoiler split, 4-pole `-24 dB/oct` jet rolloff).
  - **Resonance (`res_tuning`)**: `0 = Off` · `1 = Sundberg '75` (Mermelstein / Maeda jaw-coupled tongue carriage + automatic high-note $F_1 \ge f_0$ jaw/lip opening).
- Wired all four selectors end-to-end across `chimera-wasm`, `AudioWorklet`, `chimera-plugin` (`ChimeraParams` stepped DAW parameters), and the `Physics` encoder page in `Play` and `Sing` modes.
- Built universal macOS bundles (`ElfChimera.clap`, `ElfChimera.vst3`, `ElfChimera.component`), installed side-by-side with `CHIMERA` in `~/Library/Audio/Plug-Ins`, and verified `auval -v aumu ElCh ElfW` (`AU VALIDATION SUCCEEDED`), `cargo test --workspace`, `bun run typecheck`, and `bun test tests` (`121/121` pass).

## 2026-11-27 — Milestone 2 (Wave A) Complete: Anatomy Warp, False-Fold Growl/Belt & Studio Rig
- **Decoupled Anatomy Warp (`tract_scale`, `pharynx_warp`)**: Continuous Elf (`65%`) ↔ Giant (`155%`) vocal-tract length scaling and non-uniform pharynx-to-oral warp (`65%..145%`) decoupled from vocal-fold pitch, Courant-clamped per tube (`pharynx`, `oral`, `nasal`, `piriform`).
- **Supraglottic Growl (`growl`) & Oropharyngeal Belting (`belt`)**: Added `sources/ventricular.rs` (`VentricularValve`, Titze 1988 mucosal surface-wave + Bailly 2010 tandem-orifice false-fold oscillator locking onto $f_0/2$ subharmonics) and Titze–Worley megaphonic belt constrictor raising $F_1$ + spread-lip horn flare.
- **Sing Pre-Beat PDC & 3-Port Studio Rig (`throat_mic`, `sing_pdc`, `studio_mic`, `stereo_width`)**: Added differentiated `out_wall` / `out_lips` / `out_nose` taps in `AirwayNetwork`, `180 ms` vowel-aligned `Sing` lookahead PDC during host playback, global `CloseMic` across all modes, and 100% mono-compatible mid/side `StereoBaffle`.
- Exposed all 8 new parameters across `chimera-wasm`, `chimera-plugin` (`ChimeraParams`), and `Morph` / `Studio` / `Tone` / `Tongue` encoder pages, verified across Rust, WASM, Bun, E2E, `auval`, and `1120x800` layout lint, and installed into `~/Library/Audio/Plug-Ins`.

## Next Action
- Audition Wave A in Ableton Live, or proceed to **Milestone 3 (Wave B)**: Multi-Throat Stereo Doubler & 4-Voice SATB Choir, Sidechain Physical Talkbox, and Bestiary / Syrinx-in-Human-Throat hybrids.
