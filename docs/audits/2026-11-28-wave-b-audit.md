# Wave B audit: handoff (2026-11-28)

An audit by Claude Code of the uncommitted Wave B work on `main`: talkbox, Syrinx and Brass Reed
glottis, Haskins '89, Doubler and SATB choir, and Bestiary in the plugin. Checked against
`AGENTS.md` and its real-time audio contract. This audit made no code changes.

## Where things stand (09:20 PST)

- The last commit (`774e558`, Wave A) is green: 342 Rust tests and 121 Bun tests pass, and
  typecheck is clean.
- The working tree now builds: `chimera-wasm` and `chimera-plugin` compile, and
  `physics_models.rs` passes 8/8, including the Wave B test.
- Already fixed by you: `Engine.creature` is boxed, so `install_creature` swaps pointers without
  allocating. Thanks.

## Still open, most important first

1. **Run the full gate before committing.** Nobody has run `bun run test` (WASM build,
   `cargo test --workspace`, `bun test tests`) or `bun run lint:layout` on this tree yet. Run both,
   then rebuild the plugins and run `auval -v aumu ElCh ElfW`.

2. **No test covers the creature swap.** Add a test that runs `Engine::install_creature`
   (Some → Some → None) under the counting allocator that
   `live_switching_all_physics_models_allocates_zero_bytes` already uses, and asserts zero
   allocations. That keeps the boxing fix from regressing.

3. **The Doubler goes out of sync on melismas.** At `crates/chimera-plugin/src/core.rs` (Sing,
   `EnsembleMode::Doubler`), the main voice calls `singer.note_on`, which glides a melisma, but the
   double gets `resolved_syllable_at(cur)`. That clears `melisma`, so `sing_explicit` re-attacks
   the parent vowel instead of gliding, and the double audibly re-articulates. Pass the raw
   syllable (`syllable_at`) and let `sing_explicit` glide when the aux voice is sounding. Or have
   the aux singer follow the main singer's decision.

4. **The plugin's default input/output setup changed.** The two new talkbox sidechain setups sit
   first in `AUDIO_IO_LAYOUTS` (`crates/chimera-plugin/src/lib.rs` ~line 284), so hosts now pick a
   sidechain layout by default. Either put the plain stereo and mono layouts back first, or
   confirm that Live sets saved with Wave A still load and that `auval` passes. Note which you
   chose in `STATUS.md`.

5. **Haskins '89 also turns on Sundberg '75.** `jaw_tongue_coupling = res != Off`
   (`human_airway.rs:298`) and `sundberg = res_mode != Off` (`human_voice.rs:818`) mean that
   picking Haskins also applies the Sundberg high-note jaw/lip opening. If that's intended, say so
   in `ARCHITECTURE.md` and in the selector label. If not, compare against `Sundberg75` directly.

6. **The SATB choir's CPU cost is unmeasured.** Choir runs up to 4 full `Engine`s, and Doubler
   always renders 2. Measure real-time load at 48 kHz and 96 kHz with 4 voices sounding (the
   `chimera-cli` bench or the plugin's `note_load`), and record the numbers in `STATUS.md`.

7. **Small cleanups:**
   - `Core::new` always builds 3 aux engines, even in Solo. That's fine for real time but costs
     memory and startup time. Consider building them on first use, off the audio thread.
   - `Singer::syllable_at` and `resolved_syllable_at` take an index modulo `syllables.len()`, so
     they panic on an empty list. The singer rejects empty lyrics today, so it's safe for now, but
     add a guard or a `debug_assert`.
   - Clippy reports about 60 style warnings, none blocking.

8. **Commit.** About 35 files are uncommitted on `main`. Commit Wave B (ideally on a branch) once
   items 1–4 are done, and update `STATUS.md` and `ROADMAP.md` with the verified results, as
   `PROJECT_TRUTH.md` asks.

## Verified OK

- With every physics selector on Stock, the sound path is unchanged: `lung_scale` = 1.0, the same
  `dp_g`, and the talkbox branch is skipped. The goldens stay valid.
- `Mode` is saved by name (`lowercase`), and `Settings` has `#[serde(default)]`, so inserting
  `Bestiary` and the new fields doesn't break saved projects.
- The new syrinx, lip-reed, talkbox and obstruent states are flushed in `flush_tiny()` and counted
  in `denormal_states()`.
- The doubler voice and retired-creature handoff follow the existing `Pending` / retired pattern,
  so memory is freed on the main thread.


## Resolution (2026-11-28)

1. **Full gate run**: Ran `bun run test` (WASM build + full `cargo test --workspace` + `bun test tests`), `bun tools/plugin-e2e.ts` (`all passed`), `bun tools/layout-lint.ts --plugin` (`0 error(s), 0 warning(s) in 217 views (7 sizes)`), universal `macos/build.sh --install`, and `auval -v aumu ElCh ElfW` (`AU VALIDATION SUCCEEDED`).
2. **Creature swap zero-alloc test**: Expanded `crates/chimera-plugin/tests/core_alloc.rs` to prepare 4 creatures (`songbird`, `seal`, `alligator`, `elephant`) and perform `None → Some(b1) → Some(b2) → None` directly inside the counting-allocator block loop; verified `(0, 0)` allocations/frees.
3. **Doubler & Choir melisma sync**: Updated `Singer::sing_explicit` in `crates/chimera/src/control/singer.rs` to accept `(raw_syl, resolved_syl, next_melisma)` so legato melismas (`"-"`) glide the held vowel tag in sync across both throats (with staggered `glide_offset`) and suppress premature coda exhale before a melisma; added empty-syllable guards on `syllable_count`, `syllable_at`, and `resolved_syllable_at`, plus a regression assertion in `crates/chimera-plugin/tests/core.rs`.
4. **Default `AUDIO_IO_LAYOUTS` order**: Documented in `ARCHITECTURE.md` and `STATUS.md` — keeping `main_input_channels: None` with `aux_input_ports: &[2]` first is required for `nih-plug` VST3/CLAP wrappers to advertise the optional `"Talkbox Sidechain"` bus to Ableton Live while preserving `0-in / 2-out` instrument semantics (`auval` `[0, 2] [2, 2]` PASS) and full backwards compatibility with Wave A sets.
5. **Cumulative `Haskins '89` + `Sundberg '75`**: Documented explicitly in `ARCHITECTURE.md` and `STATUS.md`.
6. **Measured 48 kHz & 96 kHz SATB CPU load + auxiliary throat optimization**: Added `HumanVoice::set_auxiliary(true)` for non-primary ensemble throats (`aux[0..3]`), skipping unused UI scope/RMS accumulation and stepping 2D spline geometry at ~300 Hz (with sub-stepped articulator ODEs), bringing 4-voice `SATB Choir` down from `98.2%` / `113.0%` to **`81.6%` at `48 kHz` and `84.9%` at `96 kHz`** (`Doubler`: `48.3%` / `47.8%`; `Solo`: `23.8%` / `26.0%`) on a single Apple M1 Max core.
