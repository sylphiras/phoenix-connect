"use client";

import {
  ExternalE2EEKeyProvider,
  isE2EESupported,
  VideoPreset,
  Room,
  RoomEvent,
  ScreenSharePresets,
  Track,
  VideoPresets,
  type Participant,
} from "livekit-client";
import { captureSpeech, extensionFor } from "./recorder";
import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { useApp } from "@/components/AppContext";
import { api, ApiError } from "./api";
import { callKeyFor } from "./e2ee";

export interface VoiceSettings {
  inputId: string;
  outputId: string;
  noiseSuppression: boolean;
  echoCancellation: boolean;
  autoGainControl: boolean;
  pushToTalk: boolean;
  pushToTalkKey: string; // KeyboardEvent.code, e.g. "Backquote"
  volumes: Record<string, number>; // per-user volume, 0..2
  streamQuality: "720p30" | "1080p30" | "1080p60"; // free for everyone
}

const STREAM_PRESETS = {
  "720p30": ScreenSharePresets.h720fps30,
  "1080p30": ScreenSharePresets.h1080fps30,
  "1080p60": new VideoPreset(1920, 1080, 6_000_000, 60, "medium"),
} as const;

const SETTINGS_KEY = "phoenix_voice_settings";
const defaults: VoiceSettings = {
  inputId: "default",
  outputId: "default",
  noiseSuppression: true,
  echoCancellation: true,
  autoGainControl: true,
  pushToTalk: false,
  pushToTalkKey: "",
  volumes: {},
  streamQuality: "720p30",
};

function loadSettings(): VoiceSettings {
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}") };
  } catch {
    return defaults;
  }
}

interface Voice {
  room: Room | null;
  channelId: string | null;
  connecting: boolean;
  error: string;
  muted: boolean;
  deafened: boolean;
  camera: boolean;
  screen: boolean;
  speaking: Set<string>;
  participants: Participant[];
  settings: VoiceSettings;
  /** Increments on any room change so tiles re-render. */
  version: number;
  join: (channelId: string) => Promise<void>;
  leave: () => Promise<void>;
  toggleMute: () => void;
  toggleDeafen: () => void;
  toggleCamera: () => Promise<void>;
  toggleScreen: () => Promise<void>;
  updateSettings: (patch: Partial<VoiceSettings>) => void;
  setUserVolume: (userId: string, volume: number) => void;
  /** False for Stage audience members and people without the Speak permission. */
  canSpeak: boolean;
  stage: boolean;
  moderator: boolean;
  raiseHand: (raise: boolean) => Promise<void>;
  /** Stage: bring someone up to speak (false) or move them to the audience (true). "@me" for yourself. */
  setSuppress: (userId: string, suppress: boolean) => Promise<void>;
  /** Live captions: you see what people say as text. */
  captions: boolean;
  toggleCaptions: () => void;
  /** The call is end-to-end encrypted (DMs and group DMs with encryption on). */
  encrypted: boolean;
}

const Ctx = createContext<Voice | null>(null);

function livekitUrl(url: string) {
  const override = process.env.NEXT_PUBLIC_LIVEKIT_URL;
  if (override) return override;
  if (url.startsWith("/")) return `${location.protocol === "https:" ? "wss:" : "ws:"}//${location.host}${url}`;
  return url;
}

export function VoiceProvider({ children }: { children: ReactNode }) {
  const { send, state } = useApp();
  const [captions, setCaptions] = useState(false);
  const [room, setRoom] = useState<Room | null>(null);
  const [channelId, setChannelId] = useState<string | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState("");
  const [muted, setMuted] = useState(false);
  const [deafened, setDeafened] = useState(false);
  const [camera, setCamera] = useState(false);
  const [screen, setScreen] = useState(false);
  const [speaking, setSpeaking] = useState<Set<string>>(new Set());
  const [version, setVersion] = useState(0);
  const [settings, setSettings] = useState<VoiceSettings>(defaults);
  const [canSpeak, setCanSpeak] = useState(true);
  const [stage, setStage] = useState(false);
  const [moderator, setModerator] = useState(false);
  const [encrypted, setEncrypted] = useState(false);
  const live = useRef(state);
  live.current = state;
  const audioBox = useRef<HTMLDivElement>(null);
  const pttDown = useRef(false);

  useEffect(() => setSettings(loadSettings()), []);

  const bump = useCallback(() => setVersion((v) => v + 1), []);

  // Tell everyone else what we're doing in the call.
  useEffect(() => {
    if (!channelId || !room) return;
    send("voice_state_update", {
      channel_id: channelId,
      self_mute: muted,
      self_deaf: deafened,
      self_video: camera,
      self_stream: screen,
      self_captions: captions,
    });
  }, [channelId, room, muted, deafened, camera, screen, captions, send]);

  // While anyone in the call has captions on, send short clips of your own speech to be transcribed.
  const someoneWantsCaptions =
    !!channelId && state.transcription.live_captions && Object.values(state.voice).some((v) => v.channel_id === channelId && v.self_captions);
  const micId = room?.localParticipant.getTrackPublication(Track.Source.Microphone)?.track?.mediaStreamTrack.id;
  useEffect(() => {
    // Encrypted calls never send audio to the server, so no captions there.
    if (!room || !channelId || muted || !canSpeak || !someoneWantsCaptions || !micId || encrypted) return;
    const mic = room.localParticipant.getTrackPublication(Track.Source.Microphone)?.track?.mediaStreamTrack;
    if (!mic) return;
    return captureSpeech(mic, (blob, type) => {
      const form = new FormData();
      form.append("file", new File([blob], `clip.${extensionFor(type)}`, { type: type.split(";")[0] }));
      fetch(`/api/v1/channels/${channelId}/voice/captions`, {
        method: "POST",
        headers: { authorization: `Bearer ${localStorage.getItem("phoenix_token")}` },
        body: form,
      }).catch(() => {});
    });
  }, [room, channelId, muted, canSpeak, someoneWantsCaptions, micId, encrypted]);

  const applyVolumes = useCallback(
    (r: Room, deaf: boolean, s: VoiceSettings) => {
      r.remoteParticipants.forEach((p) => p.setVolume(deaf ? 0 : (s.volumes[p.identity] ?? 1)));
    },
    [],
  );

  const leave = useCallback(async () => {
    const r = room;
    setRoom(null);
    setChannelId(null);
    setCaptions(false);
    setCamera(false);
    setScreen(false);
    setSpeaking(new Set());
    send("voice_state_update", { channel_id: null });
    setEncrypted(false);
    if (r) await r.disconnect();
    if (audioBox.current) audioBox.current.innerHTML = "";
  }, [room, send]);

  const join = useCallback(
    async (cid: string) => {
      if (channelId === cid) return;
      setError("");
      setConnecting(true);
      try {
        if (room) await leave();
        const grant = await api<{ url: string; token: string; can_speak: boolean; stage?: boolean; moderator?: boolean; limits?: { audio_kbps?: number } }>(
          "POST",
          `/channels/${cid}/voice`,
        );
        const s = loadSettings();
        // Encrypted DMs get encrypted calls: media is encrypted in the browser with a key only
        // the people in the chat have, so the media server can't hear or see anything.
        const now = live.current;
        const dm = now.dms[cid];
        let e2ee: { keyProvider: ExternalE2EEKeyProvider; worker: Worker } | undefined;
        if (dm?.e2ee && now.me) {
          if (!isE2EESupported()) throw new Error("This browser can't join encrypted calls. Try a current Chrome, Edge, Firefox, or Safari.");
          const others = Object.values(now.voice).some((v) => v.channel_id === cid && v.user_id !== now.me!.id);
          const key = await callKeyFor(cid, now.me.id, others);
          const keyProvider = new ExternalE2EEKeyProvider();
          await keyProvider.setKey(key.slice().buffer);
          e2ee = { keyProvider, worker: new Worker("/livekit-e2ee-worker.mjs", { type: "module" }) };
        }
        const r = new Room({
          ...(e2ee ? { e2ee } : {}),
          adaptiveStream: true,
          dynacast: true,
          audioCaptureDefaults: {
            deviceId: s.inputId,
            noiseSuppression: s.noiseSuppression,
            echoCancellation: s.echoCancellation,
            autoGainControl: s.autoGainControl,
          },
          audioOutput: { deviceId: s.outputId },
          videoCaptureDefaults: { resolution: VideoPresets.h720.resolution },
          publishDefaults: {
            // Flares raise a server's voice quality.
            audioPreset: { maxBitrate: (grant.limits?.audio_kbps ?? 96) * 1000 },
            videoEncoding: VideoPresets.h720.encoding,
            screenShareEncoding: ScreenSharePresets.h720fps30.encoding,
          },
        });
        r.on(RoomEvent.TrackSubscribed, (track, _pub, participant) => {
          if (track.kind === Track.Kind.Audio && audioBox.current) {
            const el = track.attach();
            el.dataset.identity = participant.identity;
            audioBox.current.appendChild(el);
          }
          bump();
        })
          .on(RoomEvent.TrackUnsubscribed, (track) => {
            track.detach().forEach((el) => el.remove());
            bump();
          })
          .on(RoomEvent.ParticipantConnected, (p) => {
            p.setVolume(s.volumes[p.identity] ?? 1);
            bump();
          })
          .on(RoomEvent.ParticipantDisconnected, bump)
          .on(RoomEvent.TrackMuted, bump)
          .on(RoomEvent.TrackUnmuted, bump)
          .on(RoomEvent.LocalTrackPublished, bump)
          .on(RoomEvent.LocalTrackUnpublished, (pub) => {
            if (pub.source === Track.Source.ScreenShare) setScreen(false);
            if (pub.source === Track.Source.Camera) setCamera(false);
            bump();
          })
          .on(RoomEvent.ParticipantPermissionsChanged, (_prev, participant) => {
            // On a Stage, moderators bring people up or move them back to the audience.
            if (participant === r.localParticipant) {
              const can = !!participant.permissions?.canPublish;
              setCanSpeak(can);
              if (!can) {
                setMuted(true);
                setCamera(false);
                setScreen(false);
              }
            }
            bump();
          })
          .on(RoomEvent.ActiveSpeakersChanged, (speakers) => setSpeaking(new Set(speakers.map((p) => p.identity))))
          .on(RoomEvent.Disconnected, () => {
            setRoom((cur) => (cur === r ? null : cur));
            setChannelId((cur) => (cur === cid ? null : cur));
          });
        if (e2ee) await (r as unknown as { setE2EEEnabled: (on: boolean) => Promise<void> }).setE2EEEnabled(true);
        await r.connect(livekitUrl(grant.url), grant.token);
        setEncrypted(!!e2ee);
        await r.startAudio().catch(() => {});
        const startMuted = !grant.can_speak || s.pushToTalk;
        if (grant.can_speak) await r.localParticipant.setMicrophoneEnabled(!startMuted).catch((e) => setError(String(e.message ?? e)));
        setMuted(startMuted);
        setDeafened(false);
        setCanSpeak(grant.can_speak);
        setStage(!!grant.stage);
        setModerator(!!grant.moderator);
        setRoom(r);
        setChannelId(cid);
        bump();
      } catch (e) {
        setError(e instanceof ApiError ? e.message : String((e as Error).message ?? e));
      } finally {
        setConnecting(false);
      }
    },
    [channelId, room, leave, bump],
  );

  const toggleMute = useCallback(() => {
    if (!room || (!canSpeak && muted)) return;
    const next = !muted;
    room.localParticipant.setMicrophoneEnabled(!next).catch(() => {});
    setMuted(next);
    if (!next && deafened) {
      setDeafened(false);
      applyVolumes(room, false, settings);
    }
  }, [room, muted, deafened, settings, applyVolumes, canSpeak]);

  const raiseHand = useCallback(
    async (raise: boolean) => {
      if (!channelId) return;
      try {
        await api("PATCH", `/channels/${channelId}/voice-states/@me`, { request_to_speak: raise });
      } catch (e) {
        setError(e instanceof ApiError ? e.message : String(e));
      }
    },
    [channelId],
  );

  const setSuppress = useCallback(
    async (userId: string, suppress: boolean) => {
      if (!channelId) return;
      try {
        await api("PATCH", `/channels/${channelId}/voice-states/${userId}`, { suppress });
      } catch (e) {
        setError(e instanceof ApiError ? e.message : String(e));
      }
    },
    [channelId],
  );

  const toggleDeafen = useCallback(() => {
    if (!room) return;
    const next = !deafened;
    setDeafened(next);
    applyVolumes(room, next, settings);
    // Deafening also mutes you, like every other chat app.
    if (next && !muted) {
      room.localParticipant.setMicrophoneEnabled(false).catch(() => {});
      setMuted(true);
    }
  }, [room, deafened, muted, settings, applyVolumes]);

  const toggleCamera = useCallback(async () => {
    if (!room) return;
    try {
      await room.localParticipant.setCameraEnabled(!camera);
      setCamera(!camera);
    } catch (e) {
      setError(String((e as Error).message ?? e));
    }
  }, [room, camera]);

  const toggleScreen = useCallback(async () => {
    if (!room) return;
    try {
      // Every quality, up to 1080p at 60fps, is free for everyone.
      const preset = STREAM_PRESETS[settings.streamQuality] ?? STREAM_PRESETS["720p30"];
      await room.localParticipant.setScreenShareEnabled(!screen, {
        audio: true,
        resolution: preset.resolution,
        contentHint: settings.streamQuality === "1080p60" ? "motion" : "detail",
      }, {
        // One full-quality layer, so viewers never get dropped to a blurry low layer.
        simulcast: false,
        videoEncoding: preset.encoding,
      });
      setScreen(!screen);
    } catch (e) {
      // Cancelling the browser's picker is not an error worth showing.
      if ((e as Error).name !== "NotAllowedError") setError(String((e as Error).message ?? e));
    }
  }, [room, screen, settings.streamQuality]);

  const updateSettings = useCallback(
    (patch: Partial<VoiceSettings>) => {
      setSettings((cur) => {
        const next = { ...cur, ...patch };
        localStorage.setItem(SETTINGS_KEY, JSON.stringify(next));
        if (room) {
          if (patch.inputId) room.switchActiveDevice("audioinput", patch.inputId).catch(() => {});
          if (patch.outputId) room.switchActiveDevice("audiooutput", patch.outputId).catch(() => {});
          if (patch.noiseSuppression !== undefined || patch.echoCancellation !== undefined || patch.autoGainControl !== undefined) {
            const mic = room.localParticipant.getTrackPublication(Track.Source.Microphone)?.track;
            mic?.mediaStreamTrack
              .applyConstraints({
                noiseSuppression: next.noiseSuppression,
                echoCancellation: next.echoCancellation,
                autoGainControl: next.autoGainControl,
              })
              .catch(() => {});
          }
        }
        return next;
      });
    },
    [room],
  );

  const setUserVolume = useCallback(
    (userId: string, volume: number) => {
      updateSettings({ volumes: { ...settings.volumes, [userId]: volume } });
      if (room && !deafened) room.remoteParticipants.get(userId)?.setVolume(volume);
    },
    [room, deafened, settings.volumes, updateSettings],
  );

  // Push to talk: hold the key to speak while this tab is focused.
  useEffect(() => {
    if (!room || !settings.pushToTalk || !settings.pushToTalkKey) return;
    const down = (e: KeyboardEvent) => {
      if (e.code !== settings.pushToTalkKey || pttDown.current || deafened || !canSpeak) return;
      const t = e.target as HTMLElement;
      if (t.tagName === "TEXTAREA" || t.tagName === "INPUT") return;
      pttDown.current = true;
      room.localParticipant.setMicrophoneEnabled(true).catch(() => {});
      setMuted(false);
    };
    const up = (e: KeyboardEvent) => {
      if (e.code !== settings.pushToTalkKey || !pttDown.current) return;
      pttDown.current = false;
      room.localParticipant.setMicrophoneEnabled(false).catch(() => {});
      setMuted(true);
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
    };
  }, [room, settings.pushToTalk, settings.pushToTalkKey, deafened, canSpeak]);

  // Leave cleanly when the tab closes.
  useEffect(() => {
    const bye = () => room?.disconnect();
    window.addEventListener("beforeunload", bye);
    return () => window.removeEventListener("beforeunload", bye);
  }, [room]);

  const participants: Participant[] = room
    ? [room.localParticipant, ...Array.from(room.remoteParticipants.values())]
    : [];

  return (
    <Ctx.Provider
      value={{
        room,
        channelId,
        connecting,
        error,
        muted,
        deafened,
        camera,
        screen,
        speaking,
        participants,
        settings,
        version,
        join,
        leave,
        toggleMute,
        toggleDeafen,
        toggleCamera,
        toggleScreen,
        updateSettings,
        setUserVolume,
        canSpeak,
        stage,
        moderator,
        raiseHand,
        setSuppress,
        captions,
        encrypted,
        toggleCaptions: () => setCaptions((c) => !c),
      }}
    >
      {children}
      <div ref={audioBox} hidden aria-hidden="true" />
    </Ctx.Provider>
  );
}

export function useVoice() {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useVoice outside VoiceProvider");
  return ctx;
}
