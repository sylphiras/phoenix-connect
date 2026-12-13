"use client";

import { Track, type Participant, type TrackPublication } from "livekit-client";
import { useEffect, useRef, useState } from "react";
import { useT } from "@/lib/i18n";
import { ChannelType, displayName, type Channel } from "@/lib/types";
import { useVoice } from "@/lib/voice";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { dmName } from "./Sidebar";
import { Lock, Captions, Hand, HeadphoneOff, Headphones, Mic, MicOff, MonitorUp, PhoneOff, Settings, Video, Volume1 } from "lucide-react";
import { findUser } from "@/lib/mentions";
import { SoundboardButton, useSoundBubbles } from "./Expressions";

function VideoTrack({ pub, label }: { pub: TrackPublication; label: string }) {
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const track = pub.track;
    const el = ref.current;
    if (!track || !el) return;
    track.attach(el);
    return () => {
      track.detach(el);
    };
  }, [pub, pub.track]);
  return <video ref={ref} className="voice-video" autoPlay playsInline muted aria-label={label} />;
}

function Tile({ p, screen, actions }: { p: Participant; screen?: boolean; actions?: React.ReactNode }) {
  const { state } = useApp();
  const { t } = useT();
  const voice = useVoice();
  const user = Object.values(state.members).flat().find((m) => m.user.id === p.identity)?.user
    ?? (state.me?.id === p.identity ? state.me : undefined);
  const name = user ? displayName(user) : p.name || p.identity;
  const pub = p.getTrackPublication(screen ? Track.Source.ScreenShare : Track.Source.Camera);
  const hasVideo = pub && pub.track && !pub.isMuted;
  const micMuted = !p.isMicrophoneEnabled;
  const talking = voice.speaking.has(p.identity) && !micMuted;
  const [showVolume, setShowVolume] = useState(false);
  const isLocal = p.identity === state.me?.id;
  const bubble = useSoundBubbles()[p.identity];

  return (
    <figure className={`voice-tile ${talking ? "speaking" : ""} ${screen ? "screen" : ""}`}>
      {bubble && !screen && (
        <span key={bubble.key} className="sound-bubble" aria-hidden="true">
          {bubble.label}
        </span>
      )}
      {hasVideo ? (
        <VideoTrack pub={pub} label={screen ? t("common.voice.screen_label", { name }) : name} />
      ) : (
        <div className="voice-avatar">
          <Avatar user={user ?? { id: p.identity, username: name } as never} size={72} />
        </div>
      )}
      <figcaption>
        {screen && <span className="live-badge">{t("common.voice.streaming")}</span>}
        <span className="truncate">
          {name} {isLocal && <span className="muted">{t("common.voice.you")}</span>}
        </span>
        {micMuted && !screen && <span aria-label={t("common.voice.mute")} title={t("common.voice.mute")}><MicOff /></span>}
        {!isLocal && !screen && (
          <button className="icon-button" onClick={() => setShowVolume(!showVolume)} aria-label={t("common.voice.volume", { name })} title={t("common.voice.volume", { name })}>
            <Volume1 />
          </button>
        )}
        {actions}
      </figcaption>
      {showVolume && (
        <input
          className="volume-slider"
          type="range"
          min={0}
          max={2}
          step={0.05}
          value={voice.settings.volumes[p.identity] ?? 1}
          onChange={(e) => voice.setUserVolume(p.identity, Number(e.target.value))}
          aria-label={t("common.voice.volume", { name })}
        />
      )}
    </figure>
  );
}

export function VoiceControls({ compact = false }: { compact?: boolean }) {
  const v = useVoice();
  const { state } = useApp();
  const { t } = useT();
  const [settings, setSettings] = useState(false);
  return (
    <div className={`voice-controls ${compact ? "compact" : ""}`} role="toolbar" aria-label={t("common.voice.connected")}>
      {v.stage && !compact && <StageButtons />}
      {v.canSpeak && <button onClick={v.toggleMute} aria-pressed={v.muted} className={v.muted ? "off" : ""} title={t(v.muted ? "common.voice.unmute" : "common.voice.mute")} aria-label={t(v.muted ? "common.voice.unmute" : "common.voice.mute")}>
        {v.muted ? <MicOff /> : <Mic />}
      </button>}
      <button onClick={v.toggleDeafen} aria-pressed={v.deafened} className={v.deafened ? "off" : ""} title={t(v.deafened ? "common.voice.undeafen" : "common.voice.deafen")} aria-label={t(v.deafened ? "common.voice.undeafen" : "common.voice.deafen")}>
        {v.deafened ? <HeadphoneOff /> : <Headphones />}
      </button>
      {!compact && v.canSpeak && (
        <>
          <button onClick={v.toggleCamera} aria-pressed={v.camera} className={v.camera ? "on" : ""} title={t(v.camera ? "common.voice.camera_off" : "common.voice.camera_on")} aria-label={t(v.camera ? "common.voice.camera_off" : "common.voice.camera_on")}>
            <Video />
          </button>
          <button onClick={v.toggleScreen} aria-pressed={v.screen} className={v.screen ? "on" : ""} title={t(v.screen ? "common.voice.stop_sharing" : "common.voice.share_screen")} aria-label={t(v.screen ? "common.voice.stop_sharing" : "common.voice.share_screen")}>
            <MonitorUp />
          </button>
        </>
      )}
      {v.encrypted && (
        <span className="e2ee-call" title={t("privacy.call_encrypted")} aria-label={t("privacy.call_encrypted")} role="img">
          <Lock />
        </span>
      )}
      {!compact && state.transcription.live_captions && !v.encrypted && (
        <button onClick={v.toggleCaptions} aria-pressed={v.captions} className={v.captions ? "on" : ""} title={t(v.captions ? "common.captions.turn_off" : "common.captions.turn_on")} aria-label={t(v.captions ? "common.captions.turn_off" : "common.captions.turn_on")}>
          <Captions />
        </button>
      )}
      {!compact && v.canSpeak && <SoundboardButton />}
      <button onClick={() => setSettings(true)} title={t("common.voice.settings")} aria-label={t("common.voice.settings")}>
        <Settings />
      </button>
      <button onClick={v.leave} className="danger-bg" title={t("common.voice.leave")} aria-label={t("common.voice.leave")}>
        <PhoneOff />
      </button>
      {settings && <VoiceSettingsModal onClose={() => setSettings(false)} />}
    </div>
  );
}

/** Raise your hand, step up (moderators), or step back down to the audience. */
function StageButtons() {
  const v = useVoice();
  const { state } = useApp();
  const { t } = useT();
  const me = state.me ? state.voice[state.me.id] : undefined;
  if (v.canSpeak) {
    return (
      <button className="stage-button" onClick={() => v.setSuppress("@me", true)}>
        {t("common.stage.move_to_audience_self")}
      </button>
    );
  }
  const raised = !!me?.request_to_speak_timestamp;
  return (
    <>
      {v.moderator && (
        <button className="stage-button primary" onClick={() => v.setSuppress("@me", false)}>
          {t("common.stage.become_speaker")}
        </button>
      )}
      <button className={`stage-button ${raised ? "on" : ""}`} aria-pressed={raised} onClick={() => v.raiseHand(!raised)}>
        <Hand /> {t(raised ? "common.stage.lower_hand" : "common.stage.request_to_speak")}
      </button>
    </>
  );
}

/** A Stage: speakers up front, everyone else listening in the audience. */
function StageView({ channel }: { channel: Channel }) {
  const v = useVoice();
  const { state } = useApp();
  const { t } = useT();
  void v.version;
  const here = Object.values(state.voice).filter((s) => s.channel_id === channel.id);
  const speakerIds = new Set(here.filter((s) => !s.suppress).map((s) => s.user_id));
  const audience = here
    .filter((s) => s.suppress)
    // Raised hands first, oldest first.
    .sort((a, b) => (a.request_to_speak_timestamp ?? "~").localeCompare(b.request_to_speak_timestamp ?? "~"));
  const speakers = v.participants.filter((p) => speakerIds.has(p.identity));
  const screens = speakers.filter((p) => p.isScreenShareEnabled);
  const users = Object.values(state.members).flat();
  const userOf = (id: string) => users.find((m) => m.user.id === id)?.user ?? (state.me?.id === id ? state.me : undefined);

  return (
    <div className="voice-stage stage">
      {channel.topic && <p className="stage-topic">{channel.topic}</p>}
      <h2 className="stage-heading">{t("common.stage.speakers", { count: speakers.length })}</h2>
      <div className={`voice-grid ${screens.length ? "has-screen" : ""}`}>
        {screens.map((p) => (
          <Tile key={`${p.identity}-screen`} p={p} screen />
        ))}
        {speakers.map((p) => (
          <Tile
            key={p.identity}
            p={p}
            actions={
              v.moderator && p.identity !== state.me?.id ? (
                <button className="stage-mini" onClick={() => v.setSuppress(p.identity, true)}>
                  {t("common.stage.move_to_audience")}
                </button>
              ) : null
            }
          />
        ))}
        {speakers.length === 0 && <p className="muted stage-empty">{t("common.stage.no_speakers")}</p>}
      </div>
      <h2 className="stage-heading">{t("common.stage.audience", { count: audience.length })}</h2>
      <ul className="stage-audience">
        {audience.map((s) => {
          const u = userOf(s.user_id);
          const raised = !!s.request_to_speak_timestamp;
          return (
            <li key={s.user_id} className={raised ? "raised" : ""}>
              <Avatar user={u} size={40} />
              <span className="truncate">{u ? displayName(u) : "…"}</span>
              {raised && <span title={t("common.stage.hand_raised")} aria-label={t("common.stage.hand_raised")}><Hand /></span>}
              {v.moderator && s.user_id !== state.me?.id && (
                <button className="stage-mini" onClick={() => v.setSuppress(s.user_id, false)}>
                  {t("common.stage.invite_to_speak")}
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {v.error && <p className="error" role="alert">{v.error}</p>}
      <LiveCaptions channelId={channel.id} />
      <VoiceControls />
    </div>
  );
}

/** The main area for a voice channel or a call. */
export function VoiceView({ channel, title }: { channel: Channel; title: string }) {
  const v = useVoice();
  const { state } = useApp();
  const { t } = useT();
  const here = v.channelId === channel.id;
  const others = Object.values(state.voice).filter((s) => s.channel_id === channel.id);

  if (!here) {
    return (
      <div className="voice-lobby">
        <h2>{title}</h2>
        <p className="muted">
          {others.length ? t("common.voice.in_channel", { count: others.length }) : t("common.voice.empty")}
        </p>
        {!state.voiceEnabled ? (
          <p className="muted">{t("common.voice.disabled")}</p>
        ) : (
          <button className="primary" onClick={() => v.join(channel.id)} disabled={v.connecting}>
            {v.connecting ? t("common.voice.joining") : t("common.voice.join")}
          </button>
        )}
        {v.error && <p className="error" role="alert">{v.error}</p>}
      </div>
    );
  }

  if (channel.type === ChannelType.STAGE) return <StageView channel={channel} />;
  const screens = v.participants.filter((p) => p.isScreenShareEnabled);
  void v.version;
  return (
    <div className="voice-stage">
      <div className={`voice-grid ${screens.length ? "has-screen" : ""}`}>
        {screens.map((p) => (
          <Tile key={`${p.identity}-screen`} p={p} screen />
        ))}
        {v.participants.map((p) => (
          <Tile key={p.identity} p={p} />
        ))}
      </div>
      <LiveCaptions channelId={channel.id} />
      {v.error && <p className="error" role="alert">{v.error}</p>}
      <VoiceControls />
    </div>
  );
}

/** Live captions: the last few things said in the call, while you have captions on. */
export function LiveCaptions({ channelId }: { channelId: string }) {
  const v = useVoice();
  const { state } = useApp();
  const { t } = useT();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const someoneOn = Object.values(state.voice).some((s) => s.channel_id === channelId && s.self_captions);
  if (!someoneOn) return null;
  const recent = (state.captions[channelId] ?? []).filter((c) => now - new Date(c.at).getTime() < 20_000).slice(-3);
  const nameOf = (id: string) => {
    const p = v.participants.find((x) => x.identity === id);
    return p?.name || findUser(state, id)?.display_name || findUser(state, id)?.username || "?";
  };
  return (
    <div className="live-captions" aria-live="polite">
      <span className="captions-on muted small with-icon">
        <Captions /> {t("common.captions.on_here")}
      </span>
      {v.captions &&
        recent.map((c) => (
          <p key={`${c.user_id}-${c.at}`}>
            <strong>{nameOf(c.user_id)}:</strong> {c.text}
          </p>
        ))}
    </div>
  );
}

/** Shown above the user bar while connected anywhere. */
export function VoiceBar() {
  const v = useVoice();
  const { state, setView } = useApp();
  const { t } = useT();
  if (!v.channelId) return null;
  const server = Object.values(state.servers).find((s) => s.channels.some((c) => c.id === v.channelId));
  const ch = server?.channels.find((c) => c.id === v.channelId) ?? state.dms[v.channelId];
  return (
    <div className="voice-bar">
      <button
        className="link voice-bar-title"
        onClick={() => setView(server ? { kind: "server", serverId: server.id, channelId: v.channelId! } : { kind: "home", dmId: v.channelId! })}
      >
        <strong className="success">{t("common.voice.connected")}</strong>
        <span className="muted truncate">
          {server ? `${ch?.name ?? ""} / ${server.name}` : ch ? dmName(ch, state.me?.id) : ""}
        </span>
      </button>
      <VoiceControls compact />
    </div>
  );
}

/** People in a voice channel, listed under it in the sidebar. */
export function VoiceChannelMembers({ channelId }: { channelId: string }) {
  const { state } = useApp();
  const v = useVoice();
  const people = Object.values(state.voice).filter((s) => s.channel_id === channelId);
  if (!people.length) return null;
  const users = Object.values(state.members).flat();
  return (
    <ul className="voice-members">
      {people.map((s) => {
        const u = users.find((m) => m.user.id === s.user_id)?.user ?? (state.me?.id === s.user_id ? state.me : undefined);
        return (
          <li key={s.user_id} className={v.speaking.has(s.user_id) ? "speaking" : ""}>
            <Avatar user={u} size={20} />
            <span className="truncate">{u ? displayName(u) : "…"}</span>
            {s.request_to_speak_timestamp && <Hand aria-label="Hand raised" />}
            {s.self_stream && <span className="live-badge">LIVE</span>}
            {s.self_video && <Video aria-hidden="true" />}
            {s.suppress ? null : s.self_deaf ? <HeadphoneOff aria-hidden="true" /> : s.self_mute ? <MicOff aria-hidden="true" /> : null}
          </li>
        );
      })}
    </ul>
  );
}

function VoiceSettingsModal({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  return (
    <Modal title={t("common.voice.settings")} onClose={onClose}>
      <VoiceSettingsPanel />
      <button className="primary" onClick={onClose}>
        OK
      </button>
    </Modal>
  );
}

/** Microphone, speaker, and stream settings. These stay on this device, since devices differ. */
export function VoiceSettingsPanel() {
  const { t } = useT();
  const v = useVoice();
  const [inputs, setInputs] = useState<MediaDeviceInfo[]>([]);
  const [outputs, setOutputs] = useState<MediaDeviceInfo[]>([]);
  const [capturing, setCapturing] = useState(false);

  useEffect(() => {
    navigator.mediaDevices
      ?.enumerateDevices()
      .then((d) => {
        setInputs(d.filter((x) => x.kind === "audioinput"));
        setOutputs(d.filter((x) => x.kind === "audiooutput"));
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!capturing) return;
    const grab = (e: KeyboardEvent) => {
      e.preventDefault();
      v.updateSettings({ pushToTalkKey: e.code });
      setCapturing(false);
    };
    window.addEventListener("keydown", grab, { once: true });
    return () => window.removeEventListener("keydown", grab);
  }, [capturing, v]);

  const s = v.settings;
  return (
      <div className="stack">
        <label>
          {t("common.voice.input")}
          <select value={s.inputId} onChange={(e) => v.updateSettings({ inputId: e.target.value })}>
            {inputs.length === 0 && <option value="default">Default</option>}
            {inputs.map((d) => (
              <option key={d.deviceId} value={d.deviceId}>
                {d.label || d.deviceId}
              </option>
            ))}
          </select>
        </label>
        {outputs.length > 0 && (
          <label>
            {t("common.voice.output")}
            <select value={s.outputId} onChange={(e) => v.updateSettings({ outputId: e.target.value })}>
              {outputs.map((d) => (
                <option key={d.deviceId} value={d.deviceId}>
                  {d.label || d.deviceId}
                </option>
              ))}
            </select>
          </label>
        )}
        <label>
          {t("common.voice.stream_quality")}
          <select value={s.streamQuality} onChange={(e) => v.updateSettings({ streamQuality: e.target.value as typeof s.streamQuality })}>
            <option value="720p30">720p 30fps</option>
            <option value="1080p30">1080p 30fps</option>
            <option value="1080p60">1080p 60fps</option>
          </select>
        </label>
        <fieldset className="stack toggles">
          {(
            [
              ["noiseSuppression", "noise_suppression"],
              ["echoCancellation", "echo_cancellation"],
              ["autoGainControl", "auto_gain"],
              ["pushToTalk", "push_to_talk"],
            ] as const
          ).map(([k, label]) => (
            <label key={k}>
              <input type="checkbox" checked={s[k]} onChange={(e) => v.updateSettings({ [k]: e.target.checked })} />{" "}
              {t(`common.voice.${label}`)}
            </label>
          ))}
        </fieldset>
        {s.pushToTalk && (
          <div className="stack">
            <div className="row">
              <span>{t("common.voice.ptt_key")}:</span>
              <button onClick={() => setCapturing(true)}>
                {capturing ? t("common.voice.ptt_press") : s.pushToTalkKey || t("common.voice.ptt_none")}
              </button>
            </div>
            <small className="muted">{t("common.voice.ptt_hint")}</small>
          </div>
        )}
      </div>
  );
}
