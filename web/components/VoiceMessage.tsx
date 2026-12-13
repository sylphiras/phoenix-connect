"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { Captions, LoaderCircle, Mic, Pause, Play, RotateCw, SendHorizontal, Trash2 } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { decodeWaveform, extensionFor, startRecording, type Recorder } from "@/lib/recorder";
import { MessageFlag, type Attachment, type Channel, type Message } from "@/lib/types";
import { useApp } from "./AppContext";

const SPEEDS = [1, 1.5, 2];

function clock(secs: number) {
  const s = Math.max(0, Math.round(secs));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function isVoiceMessage(m: Message) {
  return ((m.flags ?? 0) & MessageFlag.VOICE) !== 0 && m.attachments.length === 1;
}

/** A voice message: play it, scrub the waveform, change speed, and read the transcript. */
export function VoiceMessagePlayer({ message }: { message: Message }) {
  const { t } = useT();
  const { state } = useApp();
  const a = message.attachments[0];
  const audio = useRef<HTMLAudioElement>(null);
  const [playing, setPlaying] = useState(false);
  const [pos, setPos] = useState(0);
  const [speed, setSpeed] = useState(1);
  const [showText, setShowText] = useState(false);
  const bars = useMemo(() => decodeWaveform(a.waveform, 48), [a.waveform]);
  const duration = a.duration_secs ?? 0;
  const progress = duration ? Math.min(1, pos / duration) : 0;
  const status = a.transcript_status ?? "none";
  const canTranscribe = state.transcription.enabled;

  useEffect(() => {
    const el = audio.current;
    if (!el) return;
    const time = () => setPos(el.currentTime);
    const end = () => {
      setPlaying(false);
      setPos(0);
    };
    el.addEventListener("timeupdate", time);
    el.addEventListener("ended", end);
    el.addEventListener("pause", () => setPlaying(false));
    el.addEventListener("play", () => setPlaying(true));
    return () => {
      el.removeEventListener("timeupdate", time);
      el.removeEventListener("ended", end);
    };
  }, []);

  const toggle = () => {
    const el = audio.current;
    if (!el) return;
    if (el.paused) {
      // Only one voice message plays at a time.
      document.querySelectorAll<HTMLAudioElement>("audio.voice-audio").forEach((x) => x !== el && x.pause());
      el.playbackRate = speed;
      el.play().catch(() => {});
    } else el.pause();
  };
  const seek = (e: React.MouseEvent<HTMLDivElement> | React.KeyboardEvent<HTMLDivElement>) => {
    const el = audio.current;
    if (!el || !duration) return;
    if ("key" in e) {
      if (e.key === "ArrowRight") el.currentTime = Math.min(duration, el.currentTime + 5);
      else if (e.key === "ArrowLeft") el.currentTime = Math.max(0, el.currentTime - 5);
      else return;
      e.preventDefault();
    } else {
      const r = e.currentTarget.getBoundingClientRect();
      el.currentTime = ((e.clientX - r.left) / r.width) * duration;
    }
    setPos(el.currentTime);
  };
  const nextSpeed = () => {
    const s = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length];
    setSpeed(s);
    if (audio.current) audio.current.playbackRate = s;
  };
  const retry = () => api("POST", `/channels/${message.channel_id}/messages/${message.id}/transcribe`).catch(() => {});

  return (
    <div className="voice-message">
      <div className="voice-message-row">
        <button className="voice-play" onClick={toggle} aria-label={t(playing ? "common.voicemsg.pause" : "common.voicemsg.play")} title={t(playing ? "common.voicemsg.pause" : "common.voicemsg.play")}>
          {playing ? <Pause /> : <Play />}
        </button>
        <div
          className="voice-wave"
          role="slider"
          tabIndex={0}
          aria-label={t("common.voicemsg.position")}
          aria-valuemin={0}
          aria-valuemax={Math.round(duration)}
          aria-valuenow={Math.round(pos)}
          aria-valuetext={`${clock(pos)} / ${clock(duration)}`}
          onClick={seek}
          onKeyDown={seek}
        >
          {bars.map((b, i) => (
            <span key={i} className={i / bars.length < progress ? "played" : ""} style={{ height: `${Math.max(12, b * 100)}%` }} />
          ))}
        </div>
        <span className="voice-time muted small">{clock(playing || pos ? pos : duration)}</span>
        <button className="voice-speed small" onClick={nextSpeed} aria-label={t("common.voicemsg.speed", { speed })} title={t("common.voicemsg.speed", { speed })}>
          {speed}x
        </button>
        {(canTranscribe || status === "done") && (
          <button className={`icon-button voice-transcript-button ${showText ? "on" : ""}`} onClick={() => setShowText(!showText)} aria-pressed={showText} aria-label={t("common.voicemsg.transcript")} title={t("common.voicemsg.transcript")}>
            <Captions />
          </button>
        )}
        <audio ref={audio} className="voice-audio" src={a.url} preload="metadata" />
      </div>
      {showText && (
        <div className="voice-transcript" aria-live="polite">
          {status === "done" && (a.transcript ? <p>{a.transcript}</p> : <p className="muted">{t("common.voicemsg.no_speech")}</p>)}
          {status === "pending" && (
            <p className="muted with-icon">
              <LoaderCircle className="spin" /> {t("common.voicemsg.transcribing")}
            </p>
          )}
          {(status === "failed" || status === "none") && (
            <p className="muted with-icon">
              {t(status === "failed" ? "common.voicemsg.failed" : "common.voicemsg.not_yet")}
              {canTranscribe && (
                <button className="link with-icon" onClick={retry}>
                  <RotateCw /> {t("common.voicemsg.retry")}
                </button>
              )}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

async function uploadRecording(channelId: string, blob: Blob, type: string, duration: number, waveform: string): Promise<Attachment> {
  const form = new FormData();
  form.append("duration_secs", duration.toFixed(2));
  form.append("waveform", waveform);
  form.append("file", new File([blob], `voice-message.${extensionFor(type)}`, { type: type.split(";")[0] }));
  const res = await fetch(`/api/v1/channels/${channelId}/attachments`, {
    method: "POST",
    headers: { authorization: `Bearer ${localStorage.getItem("phoenix_token")}` },
    body: form,
  });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(json?.message ?? `Upload failed (${res.status})`);
  return json as Attachment;
}

/** The record button in the composer, and the recording bar while recording. */
export function VoiceRecordButton({ channel, onError, onRecording }: { channel: Channel; onError: (e: string) => void; onRecording: (on: boolean) => void }) {
  const { t } = useT();
  const [rec, setRec] = useState<Recorder | null>(null);
  const [busy, setBusy] = useState(false);
  const [, tick] = useState(0);
  const level = useRef(0);

  useEffect(() => {
    if (!rec) return;
    const id = setInterval(() => {
      level.current = rec.level();
      tick((n) => n + 1);
    }, 100);
    return () => clearInterval(id);
  }, [rec]);
  useEffect(() => onRecording(!!rec), [rec, onRecording]);
  useEffect(() => () => rec?.cancel(), [rec]);

  const start = async () => {
    onError("");
    try {
      setRec(await startRecording());
    } catch {
      onError(t("common.voicemsg.mic_blocked"));
    }
  };
  const cancel = () => {
    rec?.cancel();
    setRec(null);
  };
  const send = async () => {
    if (!rec) return;
    setBusy(true);
    const r = await rec.stop();
    setRec(null);
    if (r.duration < 0.5) {
      setBusy(false);
      return;
    }
    try {
      const att = await uploadRecording(channel.id, r.blob, r.type, r.duration, r.waveform);
      await api("POST", `/channels/${channel.id}/messages`, { attachment_ids: [att.id], flags: MessageFlag.VOICE });
    } catch (e) {
      onError(e instanceof ApiError || e instanceof Error ? e.message : String(e));
    }
    setBusy(false);
  };

  if (!rec) {
    return (
      <button className="voice-record-button" onClick={start} disabled={busy} aria-label={t("common.voicemsg.record")} title={t("common.voicemsg.record")}>
        {busy ? <LoaderCircle className="spin" /> : <Mic />}
      </button>
    );
  }
  return (
    <div className="voice-recording" role="group" aria-label={t("common.voicemsg.recording")}>
      <button className="icon-button danger" onClick={cancel} aria-label={t("common.voicemsg.discard")} title={t("common.voicemsg.discard")}>
        <Trash2 />
      </button>
      <span className="rec-dot" aria-hidden="true" />
      <span className="voice-time">{clock(rec.elapsed())}</span>
      <span className="rec-meter" aria-hidden="true">
        <span style={{ transform: `scaleX(${Math.min(1, level.current * 6)})` }} />
      </span>
      <span className="muted small grow">{t("common.voicemsg.recording")}</span>
      <button className="primary voice-send" onClick={send} aria-label={t("common.voicemsg.send")} title={t("common.voicemsg.send")}>
        <SendHorizontal />
      </button>
    </div>
  );
}
