//! Live singing from notes: the lyrics are syllables with a cursor, and each note sings the next
//! syllable at its pitch. A key pressed while the previous one is down sings legato; a "-" in the
//! lyrics holds the vowel onto a new pitch (melisma); releasing the sounding key while another is
//! down glides back to it; velocity sets the breath; the release sings the coda.
//!
//! Real time: once built, nothing here allocates or frees, so a plugin can call it from its audio
//! thread. Only [`syllables_from`] and building a [`Singer`] allocate; do those elsewhere and hand
//! the result to [`Singer::set_syllables`]. The browser has its own copy of this logic in
//! `src/ui/singing.ts`, which also keeps the piano roll.

use crate::anatomy::human::BodyMix;
use crate::control::score::{ControlKey, Gesture};
use crate::engine::Engine;
use crate::phonetics::Syllable;
use crate::phonetics::planner::EXHALE_LABEL;
use crate::phonetics::sing::{LiveNoteOn, LiveSyllable, MelismaOptions, plan_melisma_into, plan_note_off_into, plan_note_on_timed_into};

/// Gestures planned on arrival start this far ahead of the voice clock (as the browser does).
const LEAD: f64 = 0.006;
/// Keys the singer tracks: one per MIDI note.
const MAX_KEYS: usize = 128;
/// Endings remembered, so a following note can silence their breath-out.
const MAX_TAILS: usize = 8;
/// Room for more gestures than a live note plans (18 segments at most).
const SCRATCH: usize = 256;

#[derive(Clone, Copy)]
struct Sounding {
    midi: u8,
    /// the syllable whose vowel is sounding (a melisma keeps its parent's, for the coda)
    syl: LiveSyllable,
    tag: f64,
}

/// Lyrics as a [`Singer`] holds them. Never empty: no words sing "ah". Allocates.
pub fn syllables_from(syllables: &[Syllable]) -> Vec<LiveSyllable> {
    if syllables.is_empty() {
        return vec![LiveSyllable::ah()];
    }
    syllables.iter().map(LiveSyllable::from).collect()
}

/// Breath level for a MIDI velocity (1 at the on-screen keys' default of 96).
fn breath_for(velocity: f64) -> f64 {
    0.62 + 0.4 * (velocity / 96.0).clamp(0.0, 1.0) + 0.12 * ((velocity - 96.0) / 31.0).max(0.0)
}

pub struct Singer {
    syllables: Vec<LiveSyllable>,
    cursor: usize,
    sung: Option<usize>,
    /// keys down, oldest first
    keys: Vec<u8>,
    sounding: Option<Sounding>,
    /// gesture tags: a note uses tag (articulation, breath) and tag + 1 (pitch, vibrato)
    next_tag: f64,
    /// endings (glide, coda) that may still be playing: tag, and tag + 1 for the breath-out
    tails: Vec<f64>,
    /// endings whose breath-out has not been dropped by a following note
    exhales_live: bool,
    /// explicit next-syllable melisma hint for auxiliary/choir singers driven via `sing_explicit`
    next_melisma_hint: Option<bool>,
    scratch: Vec<Gesture>,
    pub body: BodyMix,
    /// vibrato depth on held vowels (cents)
    pub vibrato: f64,
    /// Optional host PDC lookahead (s, `0.0` = live immediate): aligns every vowel start to `clock + lookahead`.
    pub lookahead: f64,
}

impl Default for Singer {
    fn default() -> Self {
        Self::new()
    }
}

impl Singer {
    pub fn new() -> Singer {
        Singer {
            syllables: vec![LiveSyllable::ah()],
            cursor: 0,
            sung: None,
            keys: Vec::with_capacity(MAX_KEYS),
            sounding: None,
            next_tag: 2.0,
            tails: Vec::with_capacity(MAX_TAILS + 1),
            exhales_live: false,
            next_melisma_hint: None,
            scratch: Vec::with_capacity(SCRATCH),
            body: BodyMix::MALE,
            vibrato: 35.0,
            lookahead: 0.0,
        }
    }

    /// The syllable the next note sings.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The syllable being sung now.
    pub fn sung(&self) -> Option<usize> {
        self.sung
    }

    /// The MIDI note sounding now.
    pub fn sounding_note(&self) -> Option<u8> {
        self.sounding.as_ref().map(|s| s.midi)
    }

    /// Gesture tag of the currently held vowel, if any (unchanged across melisma pitch glides).
    pub fn sounding_tag(&self) -> Option<f64> {
        self.sounding.as_ref().map(|s| s.tag)
    }

    /// Whether any key is down.
    pub fn any_key_down(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Number of syllables in the loaded lyrics.
    pub fn syllable_count(&self) -> usize {
        self.syllables.len().max(1)
    }

    /// Raw syllable at index `i` (wrapped; falls back to `"ah"` if empty).
    pub fn syllable_at(&self, i: usize) -> LiveSyllable {
        if self.syllables.is_empty() {
            return LiveSyllable::ah();
        }
        self.syllables[i % self.syllables.len()]
    }

    /// Whether the syllable at index `i` (wrapped) is a melisma (`"-"`).
    pub fn is_melisma_at(&self, i: usize) -> bool {
        !self.syllables.is_empty() && self.syllables[i % self.syllables.len()].melisma
    }

    /// Syllable at `i` resolved for standalone onset (if `i` is a melisma, returns its parent vowel without onset).
    pub fn resolved_syllable_at(&self, i: usize) -> LiveSyllable {
        if self.syllables.is_empty() {
            return LiveSyllable::ah();
        }
        let idx = i % self.syllables.len();
        let syl = self.syllables[idx];
        if syl.melisma {
            LiveSyllable { onset: Default::default(), ..self.parent_of(idx) }
        } else {
            syl
        }
    }

    /// New lyrics from [`syllables_from`]: the cursor goes back to the first syllable, a note
    /// still sounding keeps its own coda. Returns the old lyrics, for the caller to free
    /// somewhere it may. An empty `Vec` is ignored and handed back.
    pub fn set_syllables(&mut self, syllables: Vec<LiveSyllable>) -> Vec<LiveSyllable> {
        if syllables.is_empty() {
            return syllables;
        }
        self.cursor = 0;
        self.sung = None;
        core::mem::replace(&mut self.syllables, syllables)
    }

    /// Point the cursor at a syllable (clamped to the lyrics).
    pub fn set_cursor(&mut self, i: usize) {
        self.cursor = i.min(self.syllables.len() - 1);
    }

    fn take_tag(&mut self) -> f64 {
        let t = self.next_tag;
        self.next_tag += 2.0;
        t
    }

    /// The syllable a melisma at index i continues.
    fn parent_of(&self, i: usize) -> LiveSyllable {
        self.syllables[..=i].iter().rev().find(|s| !s.melisma).copied().unwrap_or_else(LiveSyllable::ah)
    }

    fn start_note(&mut self, e: &mut Engine, syl: LiveSyllable, midi: u8, velocity: f64) {
        self.start_note_offset(e, syl, midi, velocity, 0.0);
    }

    fn start_note_offset(&mut self, e: &mut Engine, syl: LiveSyllable, midi: u8, velocity: f64, extra_lead: f64) {
        let tag = self.take_tag();
        let from = self.sounding.take();
        self.scratch.clear();
        let o = LiveNoteOn { body: self.body, vibrato: self.vibrato, tag, legato_from: from.map(|f| (f.syl, f.midi as f64)), max_lead: (self.lookahead > 0.0).then_some(self.lookahead) };
        let vowel_t0 = plan_note_on_timed_into(&syl, midi as f64, &o, &mut self.scratch);
        let breath = breath_for(velocity);
        for g in self.scratch.iter_mut() {
            if let Some(b) = g.targets.get(ControlKey::BREATH) {
                g.targets.set(ControlKey::BREATH, b * breath);
            }
        }
        let lead = (if self.lookahead > 0.0 { (self.lookahead - vowel_t0).max(LEAD) } else { LEAD }) + extra_lead.max(0.0);
        if self.lookahead > 0.0 || extra_lead > 0.0 {
            let rel_t = e.clock() + lead;
            if self.exhales_live {
                for t in &self.tails {
                    e.release_at(t + 1.0, rel_t);
                }
            }
            if let Some(f) = &from {
                e.release_at(f.tag, rel_t);
                e.release_at(f.tag + 1.0, rel_t);
            }
        } else {
            // earlier codas may finish, but their breath-out must not open the folds on this onset
            if self.exhales_live {
                for t in &self.tails {
                    e.release(t + 1.0);
                }
            }
            if let Some(f) = &from {
                e.release(f.tag);
                e.release(f.tag + 1.0);
            }
        }
        self.exhales_live = false;
        e.schedule(&self.scratch, lead, false);
        self.sounding = Some(Sounding { midi, syl, tag });
    }

    /// Sing an explicit syllable on an auxiliary/choir voice with optional `extra_lead` micro-stagger (zero allocations).
    /// Preserves `raw_syl.melisma` so legato melismas glide the held vowel identically to `note_on`, while falling back
    /// to `resolved_syl` when no vowel is held and suppressing the coda when `next_melisma` follows.
    pub fn sing_explicit(&mut self, e: &mut Engine, raw_syl: LiveSyllable, resolved_syl: LiveSyllable, next_melisma: bool, midi: u8, velocity: f64, extra_lead: f64) {
        self.keys.retain(|&k| k != midi);
        self.keys.push(midi);
        self.next_melisma_hint = Some(next_melisma);
        if raw_syl.melisma && self.sounding.is_some() {
            self.glide_offset(e, midi, extra_lead);
        } else {
            self.start_note_offset(e, resolved_syl, midi, velocity, extra_lead);
        }
    }

    /// The held vowel moves to a new pitch (melisma, or back to a key still down).
    fn glide(&mut self, e: &mut Engine, midi: u8) {
        self.glide_offset(e, midi, 0.0);
    }

    fn glide_offset(&mut self, e: &mut Engine, midi: u8, extra_lead: f64) {
        let Some(s) = self.sounding.as_mut() else { return };
        let extra = extra_lead.max(0.0);
        if self.lookahead > 0.0 || extra > 0.0 {
            e.release_at(s.tag + 1.0, e.clock() + self.lookahead.max(0.0) + extra);
        } else {
            e.release(s.tag + 1.0);
        }
        s.midi = midi;
        let tag = s.tag;
        self.scratch.clear();
        plan_melisma_into(midi as f64, &MelismaOptions { vibrato: self.vibrato, tag }, &mut self.scratch);
        e.schedule(&self.scratch, LEAD + self.lookahead.max(0.0) + extra, false);
    }

    /// A key went down. `velocity` in MIDI units (0–127).
    pub fn note_on(&mut self, e: &mut Engine, midi: u8, velocity: f64) {
        self.keys.retain(|&k| k != midi);
        self.keys.push(midi);
        self.next_melisma_hint = None;
        let i = self.cursor % self.syllables.len();
        let syl = self.syllables[i];
        if syl.melisma && self.sounding.is_some() {
            self.glide(e, midi);
        } else if syl.melisma {
            // a melisma with nothing held: sing its vowel again, without the onset
            let parent = LiveSyllable { onset: Default::default(), ..self.parent_of(i) };
            self.start_note(e, parent, midi, velocity);
        } else {
            self.start_note(e, syl, midi, velocity);
        }
        self.sung = Some(i);
        self.cursor = (i + 1) % self.syllables.len();
    }

    /// A key went up.
    pub fn note_off(&mut self, e: &mut Engine, midi: u8) {
        self.keys.retain(|&k| k != midi);
        let Some(s) = self.sounding else { return };
        if s.midi != midi {
            return;
        }
        if let Some(&k) = self.keys.last() {
            self.glide(e, k);
            return;
        }
        self.sounding = None;
        if self.lookahead > 0.0 {
            let off_t = e.clock() + self.lookahead;
            e.release_at(s.tag, off_t);
            e.release_at(s.tag + 1.0, off_t);
        } else {
            e.release(s.tag);
            e.release(s.tag + 1.0);
        }
        self.sung = None;
        // a melisma comes next: this vowel carries on there, and the coda waits for the chain's end
        let hold_melisma = self.next_melisma_hint.take().unwrap_or_else(|| self.syllables.get(self.cursor).is_some_and(|n| n.melisma));
        if hold_melisma {
            return;
        }
        self.scratch.clear();
        plan_note_off_into(&s.syl, midi as f64, self.body, &mut self.scratch);
        if self.scratch.is_empty() {
            return;
        }
        let tag = self.take_tag();
        for g in self.scratch.iter_mut() {
            g.tag = Some(if g.label.is_some_and(|l| l.as_str() == EXHALE_LABEL) { tag + 1.0 } else { tag });
        }
        e.schedule(&self.scratch, LEAD + self.lookahead.max(0.0), false);
        self.tails.push(tag);
        if self.tails.len() > MAX_TAILS {
            self.tails.remove(0); // long finished by now
        }
        self.exhales_live = true;
    }

    /// Stop everything sung (transport stop, all-notes-off, reset). The cursor stays.
    pub fn stop_all(&mut self, e: &mut Engine) {
        if let Some(s) = self.sounding.take() {
            e.release(s.tag);
            e.release(s.tag + 1.0);
        }
        for t in &self.tails {
            e.release(*t);
            e.release(t + 1.0);
        }
        if self.lookahead > 0.0 {
            e.stop_speech();
        }
        self.tails.clear();
        self.exhales_live = false;
        self.next_melisma_hint = None;
        self.keys.clear();
        self.sung = None;
    }
}
