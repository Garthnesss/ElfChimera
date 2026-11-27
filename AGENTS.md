# AGENTS.md — ElfChimera

Antigravity, Muse Code, Claude Code, and Codex read this file as project rules when working in `/Users/gerth/Projects/ElfChimera`.

## Project Grounding (Read First)

1. `PROJECT_TRUTH.md` — ElfChimera vision, side-by-side Ableton plugin identity, and selectable physics rules.
2. `ARCHITECTURE.md` — Rust crate layout, mathematical models for each selectable physics option, WASM ABI, and plugin bridge.
3. `ROADMAP.md` — Sequenced milestones and upcoming features.
4. `STATUS.md` — Chronological verified build, test, and commit log.

## Hardware & Environment Rules

- **Mac-only** (Apple Silicon, 32 GB unified memory). Ensure `~/.cargo/bin`, `~/.bun/bin`, and `/opt/homebrew/bin` are on `PATH`.
- **Non-Destructive Physics Selectors**: `Stock` (`0`) must remain the default for `glottisModel`, `lossModel`, `fricativeModel`, and `resonanceTuning` unless a preset or user explicitly selects another model, keeping upstream golden tests deterministic and bit-exact.
- **Real-Time Audio Contract** (`docs/rust-engine.md`):
  - Transcendental math in `crates/chimera` goes strictly through `chimera::math` (`libm`).
  - Steady-state `render` and live parameter/model switches allocate **nothing** on the audio thread.
  - Every decaying filter/oscillator state must be flushed in `flush_tiny()` (`< 1e-30 → 0.0`) so WASM never hits denormal slowdowns.
  - The airway must remain finite and stable across all host sample rates (`16 kHz` Bluetooth headsets through `96 kHz` studio interfaces).

## Commands & Verification Gates

- **Build WASM + Run Full Test Suite**: `bun run test` (`wasm` build + `cargo test --workspace` + `bun test tests`)
- **Typecheck UI**: `bun run typecheck`
- **Layout Lint (Web & Plugin sizes, ≥11px Hershey text, no scroll at `1120x800`)**: `bun run lint:layout`
- **Build & Install macOS Plugins (`ElfChimera.component`, `.vst3`, `.clap`)**:
  `crates/chimera-plugin/macos/build.sh --install`
