// Recording voice messages, and short speech clips for live captions, in the browser.

const TYPES = ["audio/webm;codecs=opus", "audio/ogg;codecs=opus", "audio/mp4", "audio/webm"];

export function recordingSupported(): boolean {
  return typeof window !== "undefined" && typeof MediaRecorder !== "undefined" && !!navigator.mediaDevices?.getUserMedia;
}

function pickType(): string {
  for (const t of TYPES) if (MediaRecorder.isTypeSupported?.(t)) return t;
  return "";
}

export function extensionFor(type: string): string {
  if (type.includes("ogg")) return "ogg";
  if (type.includes("mp4")) return "m4a";
  return "webm";
}

/** Loudness of a time-domain buffer, 0 to 1. */
function rms(buf: Uint8Array): number {
  let sum = 0;
  for (let i = 0; i < buf.length; i++) {
    const v = (buf[i] - 128) / 128;
    sum += v * v;
  }
  return Math.sqrt(sum / buf.length);
}

/** Squeeze loudness samples into `bars` bars of 0-255, as base64. */
export function encodeWaveform(levels: number[], bars = 64): string {
  const out = new Uint8Array(bars);
  if (levels.length) {
    const peak = Math.max(0.02, ...levels);
    for (let i = 0; i < bars; i++) {
      const from = Math.floor((i * levels.length) / bars);
      const to = Math.max(from + 1, Math.floor(((i + 1) * levels.length) / bars));
      let m = 0;
      for (let j = from; j < to && j < levels.length; j++) m = Math.max(m, levels[j]);
      out[i] = Math.round(Math.min(1, m / peak) * 255);
    }
  }
  let s = "";
  out.forEach((b) => (s += String.fromCharCode(b)));
  return btoa(s);
}

export function decodeWaveform(b64: string | undefined, bars = 64): number[] {
  if (!b64) return Array(bars).fill(0.15);
  try {
    const raw = atob(b64);
    const vals = Array.from(raw, (c) => c.charCodeAt(0) / 255);
    if (vals.length === bars) return vals;
    return Array.from({ length: bars }, (_, i) => vals[Math.floor((i * vals.length) / bars)] ?? 0);
  } catch {
    return Array(bars).fill(0.15);
  }
}

export interface Recording {
  blob: Blob;
  type: string;
  duration: number;
  waveform: string;
}

export interface Recorder {
  /** Current loudness 0..1, for a live meter. */
  level: () => number;
  elapsed: () => number;
  stop: () => Promise<Recording>;
  cancel: () => void;
}

/** Start recording from the microphone. Rejects if the person says no. */
export async function startRecording(maxSeconds = 600): Promise<Recorder> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
  const type = pickType();
  const rec = new MediaRecorder(stream, type ? { mimeType: type, audioBitsPerSecond: 48_000 } : undefined);
  const chunks: Blob[] = [];
  rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
  const ctx = new AudioContext();
  const analyser = ctx.createAnalyser();
  analyser.fftSize = 1024;
  ctx.createMediaStreamSource(stream).connect(analyser);
  const buf = new Uint8Array(analyser.fftSize);
  const levels: number[] = [];
  let current = 0;
  const started = performance.now();
  const tick = setInterval(() => {
    analyser.getByteTimeDomainData(buf);
    current = rms(buf);
    levels.push(current);
  }, 50);
  rec.start(250);
  let finish: ((r: Recording) => void) | null = null;
  const cleanup = () => {
    clearInterval(tick);
    clearTimeout(limit);
    stream.getTracks().forEach((t) => t.stop());
    ctx.close().catch(() => {});
  };
  rec.onstop = () => {
    cleanup();
    const mime = rec.mimeType || type || "audio/webm";
    finish?.({
      blob: new Blob(chunks, { type: mime }),
      type: mime,
      duration: Math.max(0.1, (performance.now() - started) / 1000),
      waveform: encodeWaveform(levels),
    });
  };
  const limit = setTimeout(() => rec.state === "recording" && rec.stop(), maxSeconds * 1000);
  let stopped: Promise<Recording> | null = null;
  return {
    level: () => current,
    elapsed: () => (performance.now() - started) / 1000,
    stop: () => {
      if (!stopped)
        stopped = new Promise<Recording>((resolve) => {
          finish = resolve;
          if (rec.state === "recording") rec.stop();
        });
      return stopped;
    },
    cancel: () => {
      finish = null;
      if (rec.state === "recording") rec.stop();
      else cleanup();
    },
  };
}

/**
 * Live captions: listen to a microphone track and hand over short clips of speech.
 * A clip ends after a pause or at `maxSeconds`; silent clips are dropped.
 * Returns a function that stops listening.
 */
export function captureSpeech(track: MediaStreamTrack, onClip: (blob: Blob, type: string) => void, maxSeconds = 8): () => void {
  const stream = new MediaStream([track]);
  const type = pickType();
  const ctx = new AudioContext();
  const analyser = ctx.createAnalyser();
  analyser.fftSize = 1024;
  ctx.createMediaStreamSource(stream).connect(analyser);
  const buf = new Uint8Array(analyser.fftSize);
  const THRESHOLD = 0.03;
  let rec: MediaRecorder | null = null;
  let chunks: Blob[] = [];
  let voiced = 0;
  let quietSince = 0;
  let startedAt = 0;
  let stopped = false;

  const begin = () => {
    chunks = [];
    voiced = 0;
    startedAt = performance.now();
    rec = new MediaRecorder(stream, type ? { mimeType: type, audioBitsPerSecond: 32_000 } : undefined);
    rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
    const mine = rec;
    rec.onstop = () => {
      // Keep only clips with some speech in them (about a third of a second or more).
      if (voiced >= 6 && chunks.length) onClip(new Blob(chunks, { type: mine.mimeType || type }), mine.mimeType || type);
    };
    rec.start();
  };
  const end = () => {
    if (rec && rec.state === "recording") rec.stop();
    rec = null;
  };

  const tick = setInterval(() => {
    if (stopped) return;
    analyser.getByteTimeDomainData(buf);
    const loud = rms(buf) > THRESHOLD && track.enabled && !track.muted;
    const now = performance.now();
    if (loud) {
      quietSince = 0;
      if (!rec) begin();
      voiced++;
    } else if (rec && !quietSince) quietSince = now;
    if (rec && ((quietSince && now - quietSince > 700) || now - startedAt > maxSeconds * 1000)) end();
  }, 50);

  return () => {
    stopped = true;
    clearInterval(tick);
    end();
    ctx.close().catch(() => {});
  };
}
