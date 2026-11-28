# ElfChimera — Project Truth

**Status:** Initialized 2026-11-26 by Garth (`Garthnesss/ElfChimera` at `/Users/gerth/Projects/ElfChimera`), forked from `jamesondh/chimera-vocal-synth` (`1beb677`, MIT license).

## Scope is Alive (Garth, Nov 26, 2026)
ElfChimera is Garth's experimental physical-modeling vocal & creature synthesizer for Ableton Live (macOS AU / VST3 / CLAP) and the web. New ideas will continue landing iteratively; when Garth makes a new call, update the four core documents (`PROJECT_TRUTH.md`, `ARCHITECTURE.md`, `ROADMAP.md`, `STATUS.md`) with a dated note.

## Core Principles (Non-Negotiable)

1. **100% Real-Time Physical Modeling**: Every sound comes from simulated aerodynamics, vocal-fold mechanics, and branched vocal-tract acoustics in deterministic, zero-allocation Rust (`f64` internal DSP, `libm` math). No sample libraries, no neural audio on the real-time thread.
2. **Selectable Classic & Modern Physics (Never Destructive)**: Classic speech-science algorithms from the 1960s–2000s (Bell Labs, MIT, KTH, CNET, Haskins Labs, Sakakibara, Steinecke–Herzel, Wakita) are added as **live-selectable, host-automatable options** in both the plugin and the React UI—never overwriting the original `Stock` behavior. Setting all physics and transformation selectors to `Stock` / `0` preserves 100% bit-exact parity with upstream CHIMERA and keeps every golden test green.
3. **Side-by-Side Ableton Citizen**: `ElfChimera` ships under its own plugin identity (`ElfChimera.component`, `ElfChimera.vst3`, `ElfChimera.clap`, CLAP ID `com.elfworks.elfchimera`, AU `aumu` / `ElCh` / `ElfW`) so `ElfChimera` and upstream `CHIMERA` can run side-by-side in the same Ableton Live session without bundle or symbol collisions.
4. **Hardware Grounding**: Apple Silicon Mac (32 GB unified memory) primary studio target; universal (`arm64` + `x86_64`) or native Apple Silicon bundles in `~/Library/Audio/Plug-Ins`, plus WASM `AudioWorklet` in the browser.

## Milestone 1 Truth — The Three Selectable Physics Engines

All three physics upgrades are exposed as live parameters in the plugin (automatable in Ableton Live and saved per project) and on a dedicated **Physics** page in the UI (`Sing` and `Play` Voice controls):

1. **Glottal Source & Resonance Model (`glottisModel` + `resonanceTuning`)**
   - `glottisModel`:
     - **`Stock` (0)**: Upstream CHIMERA raised-cosine parametric glottal area pulse.
     - **`Fant LF '85` (1)**: *Fant, Liljencrants & Lin (1985, 1995)* — integrated Rosenberg-C / exponential return-phase glottal area waveform ($e^{-\epsilon u}$ return tail) with pitch- and effort-coordinated open quotient $O_q(f_0)$ and return-phase corner $F_a = \frac{1}{2\pi T_a}$, decoupling high-band spectral tilt from $H_1 - H_2$.
     - **`Two-Mass '72/'95` (2)**: *Ishizaka & Flanagan (1972) + Pelorson et al. (1994) + Story & Titze (1995)* — self-oscillating **two-mass mucosal-wave vocal folds** ($m_1, m_2$ coupled by shear spring $k_c$, nonlinear collision $3k_i$, smooth mobile Bernoulli flow separation on rounded fold edges, and a pre-calibrated tension-servo $Q(f_0)$ keeping MIDI pitch dead-on in tune while modal/falsetto transitions, vocal fry, and tract back-pressure coupling emerge physically).
   - `resonanceTuning`:
     - **`Off` (0)**: Upstream skull-fixed tongue body and pitch-independent vowel targets.
     - **`Sundberg '75` (1)**: *Mermelstein (1973) / Maeda (1990)* jaw-coupled tongue carriage + *Sundberg (1975)* soprano/belt formant tuning (jaw and larynx automatically open/adjust on high notes so $F_1$ tracks above $f_0$, eliminating hollow high notes).
     - **`Haskins '89` (2)**: *Saltzman & Munhall (1989)* inter-articulator jaw/lip/tongue synergy + *Rothenberg (1968)* active voiced-stop supraglottal cavity expansion sustaining pre-burst voice bars on `/b, d, g/`.

2. **Airway Boundary-Layer Losses (`lossModel`)**
   - **`Stock` (0)**: Upstream frequency-frozen viscous drag (`ω = 2π · 700 Hz`) with zero wall heat-conduction loss.
   - **`Kirchhoff '87` (1)**: *Kirchhoff (1868) / Fant (1960) / Sondhi & Schroeter (1987)* — passive time-domain **diffusive Foster RL/RC boundary-layer network** realizing frequency-dependent $\sqrt{\omega}$ viscous series loss across high frequencies plus **thermal heat-conduction shunt loss** $G_t(\omega)$ at airway pressure nodes (taming 4–12 kHz digital fizz and stabilizing $H_1 - H_2$ across $F_1$ crossings).

3. **Fricative & Front-Cavity Aeroacoustics (`fricativeModel`)**
   - **`Stock` (0)**: Upstream 2-pole (`-12 dB/oct`) turbulence filter, unbaffled dental arch (`4–6 cm²` at incisors), and inline-merged sublingual space.
   - **`Shadle '85` (1)**: *Christine Shadle (1985, 1990) / Espy-Wilson (1992) / Badin et al. (1995)* — dynamic **sublingual side-branch cavity** beneath raised tongue blade/tip (giving `/ʃ, tʃ, dʒ/` their 2.5–3.5 kHz pole-zero bark), **incisor crown baffle** narrowing the tooth aperture, separated **obstacle / palatal-velar wall-jet / lip-spoiler** dipole gains (rescuing `[ç, x, χ]` and female sibilants), and a 4-pole (`-24 dB/oct`, $\propto f^{-4}$) turbulent rolloff above the Strouhal corner.
