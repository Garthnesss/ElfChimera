# ElfChimera

A physical-modeling voice synthesizer in the browser and DAW (`AUv2`, `VST3`, `CLAP`), forked from [CHIMERA](https://github.com/jamesondh/chimera-vocal-synth) to explore selectable classic 1960s–1990s acoustic & biomechanical voice models alongside the stock FDTD airway. Every sound comes from a simulated airway (lungs, vocal folds or syrinx, a branched vocal tract, sublingual cavity, lips, nose), not from samples.

## Canonical Project Docs

- [PROJECT_TRUTH.md](PROJECT_TRUTH.md): vision, design invariants, and non-destructive upstream parity rules.
- [ARCHITECTURE.md](ARCHITECTURE.md): FDTD airway, classic physical-modeling upgrades, WASM & DAW plugin bridge.
- [ROADMAP.md](ROADMAP.md): phased milestones and future physical-modeling explorations.
- [STATUS.md](STATUS.md): live implementation and verification status.

## Selectable Classic Physics Models (`Physics` Encoder Page & DAW Automation)

All four selectors default to `0` (`Stock` / `Off`) for bit-exact upstream parity and switch live on the audio thread with zero allocations:

1. **Glottis (`glottis_model`)**: `0 = Stock` (raised-cosine) · `1 = Fant LF '85` (exponential return-phase tail & pitch-coordinated $O_q$) · `2 = Two-Mass '72` (Ishizaka–Flanagan 1972 / Story–Titze 1995 self-oscillating two-mass folds) · `3 = Syrinx '01` (Gardner–Mindlin dual-bronchus avian syrinx in the human throat with `-12..+12 st` `Harmony`) · `4 = Brass Reed '65` (Backus/Fletcher outward-striking brass/elephant lip-reed valve).
2. **Wall Loss (`loss_model`)**: `0 = Stock` (frozen 700 Hz viscous) · `1 = Kirchhoff '87` (Kirchhoff / Sondhi–Schroeter $\sqrt{\omega}$ diffusive viscous boundary shelf + AC-coupled wall thermal heat-conduction shunt).
3. **Fricative (`fricative_model`)**: `0 = Stock` (1-pole obstacle) · `1 = Shadle '85` (dynamic sublingual side-branch cavity for `/ʃ ʒ tʃ dʒ/`, incisor crown baffle, obstacle vs. palatal/velar wall-jet vs. lip spoiler split, and 4-pole `-24 dB/oct` jet rolloff).
4. **Resonance (`res_tuning`)**: `0 = Off` · `1 = Sundberg '75` (Mermelstein / Maeda jaw-coupled tongue carriage + Sundberg high-pitch $F_1 \ge f_0$ jaw/lip opening) · `2 = Haskins '89` (Saltzman–Munhall jaw/lip/tongue synergy + Rothenberg 1968 active voiced-stop cavity expansion).

## Wave A & Wave B Studio Vocal & Ensemble Features

- **Decoupled Anatomy Warp (`tract_scale`, `pharynx_warp`)**: Scale vocal-tract length (`65% Elf` … `155% Giant`) and pharynx-to-oral ratio (`65% Bright` … `145% Deep`) independently of vocal-fold pitch/mass (`Morph` encoder page & DAW automation).
- **Supraglottic Growl (`growl`) & Belt (`belt`)**: Self-oscillating Titze/Bailly ventricular false-fold subharmonic valve (`f0 / 2` *kargyraa* & rock growl) and Titze–Worley megaphonic belt constrictor (`Tone` / `Morph` / `Tongue` pages).
- **Multi-Throat Doubler & 4-Voice Polyphonic SATB Choir (`ensemble`, `ensemble_spread`)**: Physical dual-airway stereo double-tracker (`DBL`, uncorrelated biological drift/jitter + ±3.2% tract detune + 14 ms consonant stagger) and 4-voice polyphonic `SATB` choir (`Bass`, `Tenor`, `Alto`, `Soprano` sharing each lyric syllable across simultaneous chord notes, with per-voice MPE bend).
- **Sidechain Physical Talkbox (`talkbox` + `"Talkbox Sidechain"` input)**: Route any external synth, guitar, or drum track into ElfChimera's DAW sidechain input to drive the articulating 3D FDTD pharynx/mouth like a 1973 Heil Talk Box (with automatic internal PolyBLEP sawtooth carrier fallback when unrouted).
- **Bestiary Mode in DAW**: Play non-human physical airways (`Songbird`, `Seal`, `Alligator`, `Elephant`) directly inside Ableton Live with live airway telemetry, calls, and MIDI pitch/call mapping.
- **3-Port Sub Mic & Studio Rig (`throat_mic`, `sing_pdc`, `studio_mic`, `stereo_width`)**: Differentiated throat/cheek wall contact-mic blend (`Sub mic`), optional `180 ms` Sing pre-beat vowel-on-grid PDC (`On-beat`), global proximity/compressor `Mic FX`, and 100% mono-compatible mid/side head-baffle `Stereo` width (`Studio` page in the DAW plugin).

## Wave C Extreme Growl & Voice Transformation (`Grit` & `Xform` Pages)

- **4-Regime Supraglottic Growl (`growl_mode`) & Fold Asymmetry (`asymmetry`)**: Switch between `Kargyraa '01` ($f_0/2$ & $f_0/3$), `Aryepiglottic '04` (pitch-independent ~68 Hz fleshy sphincter + pulsed `Re²` jet roar), `Bifurcation '95` (coupled logistic chaos), and `Fry Scream '96` (with Riemann nonlinear wave-steepening shocks), plus Steinecke–Herzel left/right fold asymmetry.
- **Tuvan *Sygyt* Overtone Lock (`overtone_focus`)**: Merges $F_2/F_3$ into a high-Q $6 f_0\dots 15 f_0$ whistle overtone above a sustained fundamental or Kargyraa drone.
- **Atmosphere Gas (`atmosphere`), Wall Material (`wall_material`), Ingressive (`ingressive`) & Voice DNA (`voice_dna`)**: Morph tract gas ($\text{SF}_6$ ↔ Air ↔ Heliox), 2nd-order throat wall materials (`Flesh`, `Bullfrog Sac`, `Carved Bone`, `Bronze Cyborg`), inhaled reverse-airflow phonation, and `Sprite ↔ Elder` Voice DNA.
- **Wakita '73 Sidechain Mouth Puppeteer (`shadow_puppet`)**: Real-time 8-order PARCOR & formant-balance tracker allowing live mic/synth `"Talkbox Sidechain"` audio to puppeteer the FDTD mouth (`jaw`, `tongue`, `lips`, `sibilance`, breath) at zero neural latency.

## Vision & scope

1. **One instrument**: a physically modeled voice (lungs, vocal folds, throat, mouth). No
   samples, no neural audio.
2. **The web app is the primary surface**: anyone should be able to make songs in it without
   an LLM's help. Mobile is the likely next surface. The plugin (CLAP/VST3/AU) still ships, but
   it's secondary.
3. **As realistic as we can make it**: the main push is to see how close the simulation gets to
   a real voice. The robotic, Vocaloid-like sound people like today stays playable as a preset
   ([#93](https://github.com/jamesondh/chimera-vocal-synth/issues/93)).
4. **Languages enter through one shared front-end design**, not one-off hacks. Each needs a
   native speaker's check and must leave English unchanged.
5. **The design language (the vector display) is settled**; the look within it can still evolve.
6. **Nothing copyrighted in git**; MIT; a deterministic, real-time-safe engine.
7. **The 3D head can be worn by a body** ([docs/rig.md](docs/rig.md)), for the videos people
   make with the voice, posed by joint angles or moved by other tools' motion (Mixamo, BVH,
   glTF): a small library, not animation software (no timeline, no renderer).
8. **Not now**: a DAW or sequencer, a light theme, multi-voice dialogue, translating the
   interface (the voice speaks and sings many languages; the labels stay in English).

## What it does

- **Play**: drag the tongue, lips and jaw in a live cutaway of the head; vowel pad, encoders,
  computer keyboard and Web MIDI.
- **Speak**: English text (CMUdict with a letter-to-sound fallback), Turkish text (EN/TR) or
  IPA, turned into gestures and prosody, with the gestural score and a consonant chart on screen.
  In IPA mode a notice under the box lists the symbols and marks the voice doesn't say
  (`chimera render speech` prints the same as warnings).
- **Sing**: type words and the **Sing** button sings them to a tune picked by its mood, each line
  fitted to a phrase of it (Tempo and Key on the Voice screen); **Record video** sings it again into a
  9:16 clip to share. The keys sing the same words a syllable at a time, legato or not, onto a
  pitch roll; consonants land before the beat. Lyrics can be English, Turkish (chosen with EN/TR:
  Latin script can't tell them apart), Korean (Hangul: one block per note, with Korean sound
  rules), Japanese (kana, one mora per note) or Russian; each language is a front end
  ([docs/language-front-ends.md](docs/language-front-ends.md)).
- **Beatbox**: pads and a step sequencer, every drum an articulatory gesture.
- **Bestiary**: songbird (two-voice syrinx), seal, alligator and elephant.
- **Duet** (`?show=<id>`): two 3D heads replay a pre-rendered song.

Male, female and child bodies blend continuously. Everything on screen animates from live
engine state: pressure in the airway, airflow, the vocal folds, spectra and formants.

## Run it

Needs Rust with the `wasm32-unknown-unknown` target, and Bun.

```sh
bun install
bun run dev        # builds the wasm, then Vite on 127.0.0.1:5317
bun run test       # wasm build, cargo test --workspace, bun test tests
```

The AudioWorklet needs a secure context, so open it on localhost or over HTTPS (for example
`tailscale serve`). Vercel builds it with `vercel.json`.

## As a plugin

Early: a CLAP, VST3 and AU instrument for macOS, and CLAP and VST3 for Windows, with the same UI in
a webview, in a window you can resize. On Linux (CLAP and VST3) the same UI opens in your web browser.
MIDI notes sing the lyrics, one syllable per note (Sing); play the posture you've set (Play); say
the next line of text (Speak); or play mouth drums and hum, with a beat that follows the host's tempo
(Beatbox). Everything saves with the project, and the voice parameters can be automated.

On a Mac (signed and notarised) or on Linux (x86_64), the release installs with one command (or
download it from [chimera.audio/plugin](https://chimera.audio/plugin/)):

```sh
curl -fsSL https://chimera.audio/install.sh | sh
```

To build it yourself, with Xcode's command line tools as well as the above:

```sh
crates/chimera-plugin/macos/build.sh --install
```

Or, with GitHub's `gh` logged in, install CI's newest build without building anything:

```sh
crates/chimera-plugin/macos/update.sh
```

To build it on Linux: `crates/chimera-plugin/linux/build.sh --install`. On Windows, in Git Bash with
Rust's MSVC toolchain: `crates/chimera-plugin/windows/build.sh --install`. The Windows build isn't
released yet. See [docs/plugin.md](docs/plugin.md), "Releases".

Offline renders and measurement:

```sh
cargo run --release -p chimera-cli -- render speech|text|song|notes|beatbox|creature|vowels …
cargo run --release -p chimera-cli -- diagnose       # nasal leakage, formants, bandwidths, pitch
cargo run --release -p chimera-cli -- compare csd    # against a real singer (docs/csd-comparison.md)
cargo run --release -p chimera-cli -- compare tsp    # against 23 real speakers (docs/speech-comparison.md)
bun tools/spectrogram.ts in.wav out.png
bun tools/musicxml-to-notes.ts score.mxl P1 --out p1.json   # a score's part → `render notes` melody
```

## Docs

- [docs/architecture.md](docs/architecture.md): the acoustic model (FDTD airway, sources,
  anatomy, gestures), and its [references and credits](docs/architecture.md#references-and-credits).
- [docs/rust-engine.md](docs/rust-engine.md): the engine's real-time and determinism contract,
  and the browser boundary.
- [docs/ui-redesign.md](docs/ui-redesign.md) and [docs/mockups/](docs/mockups/): the vector
  display look.
- [docs/csd-comparison.md](docs/csd-comparison.md): scoring the voice against the Children's
  Song Dataset.
- [docs/speech-comparison.md](docs/speech-comparison.md): scoring the speech against real
  speakers, phone by phone (the TSP speech database).
- [docs/russian.md](docs/russian.md): how Russian text is read, and what is approximate.
- [docs/turkish.md](docs/turkish.md): how Turkish text is read: k, g and l, ğ, stress.
- [docs/hill-climb/](docs/hill-climb/): the rules and log for tuning the voice one measured
  step at a time.
- [docs/rig.md](docs/rig.md): the body rig the 3D head can be worn on.

Contributing: see [CONTRIBUTING.md](CONTRIBUTING.md). Agents: see [AGENTS.md](AGENTS.md).

## License

[MIT](LICENSE). Bundled third-party files keep their own licenses: the CMU Pronouncing
Dictionary ([public/data/CMUDICT-LICENSE.txt](public/data/CMUDICT-LICENSE.txt)), the fonts
([public/fonts/](public/fonts/)) and the body rig's mesh (CC0, MakeHuman and MPFB2:
[docs/rig.md](docs/rig.md#provenance)).
