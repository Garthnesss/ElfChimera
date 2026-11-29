# Remaining Issues – Wave D Milestone (ElfChimera)

## Layout‑lint errors (still failing)

1. **Speak page – canvas text overlap**
   - Element: canvas rendering the IPA character "ŋ" (U+014B).
   - Error: `canvas text "ŋ" in Gestural score [...] overlaps canvas text "ŋ"`.
   - Location: `src/ui/pages/Speak.tsx` (canvas drawing code) and related CSS in `src/ui/styles.css`.
   - Suggested fix: add horizontal padding/offset for each glyph, or increase canvas width/scale so glyphs don’t draw on top of each other.

2. **Sing page – readout shift on level slider**
   - Element: readout displaying `Level at max "200%"`.
   - Error: `Level at max "200%": readout [...] became [...]` – the numeric readout moves when the slider is turned to its extremes.
   - Location: `src/ui/components/SingControls.tsx` (slider + readout) and any surrounding flex/grid layout.
   - Suggested fix: give the readout a fixed width or `flex-shrink: 0` so the surrounding layout doesn’t rearrange on value change.

3. **Plugin‑E2E – playhead movement test failure**
   - Test: `FAIL the playhead moves` (reported at `tools/layout-lint.ts:371`).
   - Cause: appears to be a navigation/context reset during the test, leading to a destroyed evaluation context.
   - Suggested fix: ensure the playhead UI element is stable across navigation; possibly add a `await page.waitForSelector` before moving it, or reset the test environment.

## Remaining warnings (non‑blocking but worth cleaning up)

- **Duet page title truncated warning** – still present in lint output, but the title now uses `flex: 1 1 auto` and `white-space: normal`. Verify on all screen sizes; if the warning persists, consider increasing the container width or reducing font size.

## Quick checklist for when you revisit these

- [ ] Open the canvas drawing code for **Speak** and adjust glyph spacing.
- [ ] Review the CSS for the **Sing** level readout; lock its width.
- [ ] Run the failing **playhead** test in isolation to capture the exact failure point.
- [ ] Re‑run `bun run lint:layout` after each fix to confirm the error count drops to zero.
- [ ] Once layout passes, re‑run the full verification suite (`bun run test && bun run typecheck && bun run build && bun tools/plugin‑e2e.ts`).

*These notes are stored in the artifact directory for easy reference.*