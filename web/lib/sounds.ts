/**
 * Soundboard playback. The built-in Phoenix sounds are made on the fly with Web Audio, so there
 * are no audio files to ship or license. Server sounds are short uploaded clips.
 */

export const DEFAULT_SOUNDS: { sound_id: string; name: string }[] = [
  { sound_id: "default:chime", name: "Chime" },
  { sound_id: "default:pop", name: "Pop" },
  { sound_id: "default:whoosh", name: "Whoosh" },
  { sound_id: "default:fanfare", name: "Fanfare" },
  { sound_id: "default:boing", name: "Boing" },
  { sound_id: "default:drumroll", name: "Drumroll" },
  { sound_id: "default:sparkle", name: "Sparkle" },
  { sound_id: "default:rise", name: "Phoenix rise" },
];

let ctx: AudioContext | null = null;
function audio(): AudioContext {
  ctx ??= new AudioContext();
  if (ctx.state === "suspended") void ctx.resume();
  return ctx;
}

type Out = { ac: AudioContext; out: GainNode; t: number };

function tone({ ac, out, t }: Out, freq: number, start: number, length: number, type: OscillatorType = "sine", peak = 0.35, endFreq?: number) {
  const o = ac.createOscillator();
  const g = ac.createGain();
  o.type = type;
  o.frequency.setValueAtTime(freq, t + start);
  if (endFreq) o.frequency.exponentialRampToValueAtTime(endFreq, t + start + length);
  g.gain.setValueAtTime(0.0001, t + start);
  g.gain.exponentialRampToValueAtTime(peak, t + start + 0.01);
  g.gain.exponentialRampToValueAtTime(0.0001, t + start + length);
  o.connect(g).connect(out);
  o.start(t + start);
  o.stop(t + start + length + 0.02);
}

function noise({ ac, out, t }: Out, start: number, length: number, peak: number, filterFrom: number, filterTo: number) {
  const buf = ac.createBuffer(1, Math.ceil(ac.sampleRate * length), ac.sampleRate);
  const data = buf.getChannelData(0);
  for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1;
  const src = ac.createBufferSource();
  src.buffer = buf;
  const f = ac.createBiquadFilter();
  f.type = "bandpass";
  f.Q.value = 1.2;
  f.frequency.setValueAtTime(filterFrom, t + start);
  f.frequency.exponentialRampToValueAtTime(filterTo, t + start + length);
  const g = ac.createGain();
  g.gain.setValueAtTime(0.0001, t + start);
  g.gain.linearRampToValueAtTime(peak, t + start + length * 0.4);
  g.gain.exponentialRampToValueAtTime(0.0001, t + start + length);
  src.connect(f).connect(g).connect(out);
  src.start(t + start);
}

const SYNTHS: Record<string, (o: Out) => void> = {
  "default:chime": (o) => {
    tone(o, 1046.5, 0, 0.9, "sine", 0.3);
    tone(o, 1318.5, 0.12, 0.9, "sine", 0.25);
    tone(o, 1568, 0.24, 1.2, "sine", 0.22);
  },
  "default:pop": (o) => tone(o, 600, 0, 0.12, "sine", 0.5, 120),
  "default:whoosh": (o) => noise(o, 0, 0.7, 0.5, 300, 3000),
  "default:fanfare": (o) => {
    const notes = [523.25, 659.25, 783.99, 1046.5];
    notes.forEach((f, i) => tone(o, f, i * 0.13, i === 3 ? 0.8 : 0.16, "sawtooth", 0.12));
    tone(o, 783.99, 0.39, 0.8, "sawtooth", 0.08);
  },
  "default:boing": (o) => tone(o, 180, 0, 0.6, "triangle", 0.45, 520),
  "default:drumroll": (o) => {
    for (let i = 0; i < 18; i++) noise(o, i * 0.06, 0.07, 0.25 + i * 0.015, 180, 120);
    tone(o, 90, 1.1, 0.5, "sine", 0.6, 45);
    noise(o, 1.1, 0.6, 0.35, 5000, 8000);
  },
  "default:sparkle": (o) => {
    [2093, 2637, 3136, 2349, 2793, 3520].forEach((f, i) => tone(o, f, i * 0.07, 0.35, "sine", 0.12));
  },
  "default:rise": (o) => {
    tone(o, 220, 0, 1.4, "sawtooth", 0.08, 880);
    tone(o, 330, 0.05, 1.4, "triangle", 0.12, 1320);
    noise(o, 0.2, 1.2, 0.12, 400, 6000);
    tone(o, 1760, 1.25, 0.6, "sine", 0.18);
  },
};

const clips = new Map<string, HTMLAudioElement>();

/** Play a soundboard sound on this device. Volume is the sound's own volume times yours (0 to 1). */
export function playSound(soundId: string, volume: number, url?: string | null) {
  const v = Math.max(0, Math.min(1, volume));
  if (v === 0) return;
  const synth = SYNTHS[soundId];
  if (synth) {
    try {
      const ac = audio();
      const out = ac.createGain();
      out.gain.value = v;
      out.connect(ac.destination);
      synth({ ac, out, t: ac.currentTime + 0.02 });
    } catch {}
    return;
  }
  const src = url ?? `/api/v1/soundboard-sounds/${soundId}`;
  // A fresh element each time so sounds can overlap, like they do in a busy call.
  const el = clips.get(src)?.cloneNode() as HTMLAudioElement | undefined ?? new Audio(src);
  if (!clips.has(src)) clips.set(src, el);
  el.volume = v;
  void el.play().catch(() => {});
}

/** How long an audio file is, in seconds (to check the 5 second limit before uploading). */
export function audioDuration(file: File): Promise<number> {
  return new Promise((resolve) => {
    const el = new Audio();
    const url = URL.createObjectURL(file);
    el.preload = "metadata";
    el.onloadedmetadata = () => {
      URL.revokeObjectURL(url);
      resolve(el.duration);
    };
    el.onerror = () => {
      URL.revokeObjectURL(url);
      resolve(NaN);
    };
    el.src = url;
  });
}
