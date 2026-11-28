import { useStore } from "../store.ts";
import type { VoiceSource } from "../../wasm/types.ts";
import { EncoderPages, type EncoderPage } from "./Encoder.tsx";

const NOTE = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
export const noteName = (f: number) => {
  const m = Math.round(69 + 12 * Math.log2(f / 440));
  return `${NOTE[((m % 12) + 12) % 12]}${Math.floor(m / 12) - 1}`;
};

const pct = (v: number) => ({ value: String(Math.round(v * 100)), unit: "%" });
const cm = (v: number) => ({ value: v.toFixed(1), unit: "cm" });
const signedCm = (v: number) => ({ value: `${v >= 0 ? "+" : ""}${v.toFixed(1)}`, unit: "cm" });

const signedSt = (v: number) => ({ value: `${Math.round(v) > 0 ? "+" : ""}${Math.round(v)}`, unit: "st" });
const signedPct = (v: number) => {
  const n = Math.round(v * 100);
  return { value: `${n > 0 ? "+" : ""}${n}`, unit: "%" };
};
const gasFmt = (v: number) => {
  const n = Math.round(v * 100);
  const unit = n < -15 ? "SF6" : n > 15 ? "He" : "Air";
  return { value: `${n > 0 ? "+" : ""}${n}`, unit };
};

const GLOTTIS_FMT: { value: string; unit: string }[] = [
  { value: "COS", unit: "Stock" },
  { value: "LF", unit: "Fant 85" },
  { value: "2M", unit: "Mass 72" },
  { value: "SYR", unit: "Bird 01" },
  { value: "REED", unit: "Brass 65" },
];
const LOSS_FMT: { value: string; unit: string }[] = [
  { value: "FIX", unit: "Stock" },
  { value: "K87", unit: "Sondhi" },
];
const FRIC_FMT: { value: string; unit: string }[] = [
  { value: "1P", unit: "Stock" },
  { value: "S85", unit: "Shadle" },
];
const RES_FMT: { value: string; unit: string }[] = [
  { value: "OFF", unit: "Stock" },
  { value: "S75", unit: "Sundbg" },
  { value: "H89", unit: "Haskns" },
];
const GROWL_FMT: { value: string; unit: string }[] = [
  { value: "KRG", unit: "Sub" },
  { value: "ARY", unit: "Flap" },
  { value: "BIF", unit: "Chaos" },
  { value: "FRM", unit: "Shock" },
];
const WALL_FMT: { value: string; unit: string }[] = [
  { value: "FLS", unit: "Stock" },
  { value: "SAC", unit: "Frog" },
  { value: "BON", unit: "Wood" },
  { value: "BRZ", unit: "Metal" },
];
const FLOW_FMT: { value: string; unit: string }[] = [
  { value: "EXH", unit: "Out" },
  { value: "INH", unit: "In" },
];

const pickFmt = (table: { value: string; unit: string }[]) => (v: number) => table[Math.min(table.length - 1, Math.max(0, Math.round(v)))];

/** Extreme growl regimes, left-right asymmetry, and Tuvan Sygyt overtone lock. */
export function gritEncoderPage(s: VoiceSource, setSource: (v: Partial<VoiceSource>) => void): EncoderPage {
  return {
    name: "Grit",
    encoders: [
      { label: "Growl", value: s.growl, min: 0, max: 1, onChange: (v) => setSource({ growl: v }), format: pct },
      { label: "Mode", value: s.growlMode, min: 0, max: 3, step: 1, onChange: (v) => setSource({ growlMode: Math.round(v) }), format: pickFmt(GROWL_FMT) },
      { label: "Asym", value: s.asymmetry, min: 0, max: 1, onChange: (v) => setSource({ asymmetry: v }), format: pct },
      { label: "Sygyt", value: s.overtoneFocus, min: 0, max: 1, onChange: (v) => setSource({ overtoneFocus: v }), format: pct },
    ],
  };
}

/** Voice DNA, atmosphere gas, throat wall material, and ingressive airflow direction. */
export function xformEncoderPage(s: VoiceSource, setSource: (v: Partial<VoiceSource>) => void): EncoderPage {
  return {
    name: "Xform",
    encoders: [
      { label: "DNA", value: s.voiceDna, min: -1, max: 1, onChange: (v) => setSource({ voiceDna: v }), format: signedPct },
      { label: "Gas", value: s.atmosphere, min: -1, max: 1, onChange: (v) => setSource({ atmosphere: v }), format: gasFmt },
      { label: "Walls", value: s.wallMaterial, min: 0, max: 3, step: 1, onChange: (v) => setSource({ wallMaterial: Math.round(v) }), format: pickFmt(WALL_FMT) },
      { label: "Flow", value: s.ingressive, min: 0, max: 1, step: 1, onChange: (v) => setSource({ ingressive: Math.round(v) }), format: pickFmt(FLOW_FMT) },
    ],
  };
}

/** Selectable classic physical-modeling algorithms, shared across Play and Sing encoder pages. */
export function physicsEncoderPage(s: VoiceSource, setSource: (v: Partial<VoiceSource>) => void): EncoderPage {
  return {
    name: "Physics",
    encoders: [
      { label: "Glottis", value: s.glottisModel, min: 0, max: 4, step: 1, onChange: (v) => setSource({ glottisModel: Math.round(v) }), format: pickFmt(GLOTTIS_FMT) },
      { label: "Wall loss", value: s.lossModel, min: 0, max: 1, step: 1, onChange: (v) => setSource({ lossModel: Math.round(v) }), format: pickFmt(LOSS_FMT) },
      { label: "Fricative", value: s.fricativeModel, min: 0, max: 1, step: 1, onChange: (v) => setSource({ fricativeModel: Math.round(v) }), format: pickFmt(FRIC_FMT) },
      { label: "Resonance", value: s.resonanceTuning, min: 0, max: 2, step: 1, onChange: (v) => setSource({ resonanceTuning: Math.round(v) }), format: pickFmt(RES_FMT) },
    ],
  };
}

/**
 * Play mode's controls: the voice and the articulators without a handle, four at a time
 * (OP-1 style). Values live in the store as before.
 */
export function VoiceControls() {
  const s = useStore((st) => st.source);
  const setSource = useStore((st) => st.setSource);
  const a = useStore((st) => st.artic);
  const setArtic = useStore((st) => st.setArtic);
  const pages: EncoderPage[] = [
    {
      name: "Voice",
      encoders: [
        { label: "Pitch", value: s.f0, min: 40, max: 1100, log: true, onChange: (v) => setSource({ f0: v }), format: (v) => ({ value: v.toFixed(0), unit: `Hz ${noteName(v)}` }) },
        { label: "Breath", value: s.pressure, min: 2, max: 22, onChange: (v) => setSource({ pressure: v }), format: (v) => ({ value: v.toFixed(1), unit: "cmH₂O" }) },
        { label: "Pressed", value: s.tension, min: 0, max: 1, onChange: (v) => setSource({ tension: v }), format: pct },
        { label: "Vibrato", value: s.vibratoDepth, min: 0, max: 120, onChange: (v) => setSource({ vibratoDepth: v }), format: (v) => ({ value: v.toFixed(0), unit: "cents" }) },
      ],
    },
    {
      name: "Tone",
      encoders: [
        { label: "Bright", value: s.brightness, min: 0, max: 1, onChange: (v) => setSource({ brightness: v }), format: pct },
        { label: "Breathy", value: s.breathiness, min: 0, max: 1, onChange: (v) => setSource({ breathiness: v }), format: pct },
        { label: "Rough", value: s.roughness, min: 0, max: 1, onChange: (v) => setSource({ roughness: v }), format: pct },
        { label: "Fry", value: s.fry, min: 0, max: 1, onChange: (v) => setSource({ fry: v }), format: pct },
      ],
    },
    {
      name: "Morph",
      encoders: [
        { label: "Tract", value: s.tractScale, min: 0.65, max: 1.55, onChange: (v) => setSource({ tractScale: v }), format: pct },
        { label: "Pharynx", value: s.pharynxWarp, min: 0.65, max: 1.45, onChange: (v) => setSource({ pharynxWarp: v }), format: pct },
        { label: "Belt", value: s.belt, min: 0, max: 1, onChange: (v) => setSource({ belt: v }), format: pct },
        { label: "Talkbox", value: s.talkbox, min: 0, max: 1, onChange: (v) => setSource({ talkbox: v }), format: pct },
      ],
    },
    {
      name: "Mouth",
      encoders: [
        { label: "Rounding", value: 1 - a.lipWidth, min: 0, max: 1, onChange: (v) => setArtic({ lipWidth: 1 - v }), format: pct },
        { label: "Lips open", value: a.lipAp, min: -0.3, max: 2.2, onChange: (v) => setArtic({ lipAp: v }), format: cm },
        { label: "Protrude", value: a.lipProt, min: -0.1, max: 1.4, onChange: (v) => setArtic({ lipProt: v }), format: cm },
        { label: "Jaw", value: a.jaw, min: 0, max: 2.4, onChange: (v) => setArtic({ jaw: v }), format: cm },
      ],
    },
    {
      name: "Tongue",
      encoders: [
        { label: "Root", value: a.root, min: -0.9, max: 0.9, onChange: (v) => setArtic({ root: v }), format: signedCm },
        { label: "Tip curl", value: a.ttCurl, min: 0, max: 1, onChange: (v) => setArtic({ ttCurl: v }), format: pct },
        { label: "Puppet", value: s.shadowPuppet, min: 0, max: 1, onChange: (v) => setSource({ shadowPuppet: v }), format: pct },
        { label: "Sub mic", value: s.throatMic, min: 0, max: 1, onChange: (v) => setSource({ throatMic: v }), format: pct },
      ],
    },
    {
      name: "Throat",
      encoders: [
        { label: "Soft palate", value: a.velum, min: -0.25, max: 1.2, onChange: (v) => setArtic({ velum: v }), format: (v) => (v <= 0 ? { value: "Shut", unit: "" } : { value: v.toFixed(2), unit: "cm²" }) },
        { label: "Larynx", value: a.larynx, min: -1.5, max: 1.5, onChange: (v) => setArtic({ larynx: v }), format: signedCm },
        { label: "Twang", value: a.epilarynx, min: 0, max: 1, onChange: (v) => setArtic({ epilarynx: v }), format: pct },
        { label: "Harmony", value: s.syrinxInterval, min: -12, max: 12, step: 1, onChange: (v) => setSource({ syrinxInterval: Math.round(v) }), format: signedSt },
      ],
    },
    gritEncoderPage(s, setSource),
    xformEncoderPage(s, setSource),
    physicsEncoderPage(s, setSource),
  ];
  return <EncoderPages label="Voice" pages={pages} />;
}
