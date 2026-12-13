"use client";

/* More user settings pages: mic and camera tests, chat, streamer mode, advanced, billing and
   subscriptions. */

import { useEffect, useRef, useState, type ReactNode } from "react";
import { useT } from "@/lib/i18n";
import { useSettings } from "@/lib/settings";
import { useVoice } from "@/lib/voice";
import { playSound } from "@/lib/sounds";
import { CreditCard, Gift, Receipt, Sparkles, Video, VideoOff } from "lucide-react";

function Toggle({ label, hint, checked, onChange }: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="switch-row">
      <span>
        <span className="switch-label">{label}</span>
        {hint && <span className="switch-hint">{hint}</span>}
      </span>
      <input type="checkbox" role="switch" className="switch" checked={checked} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

function Group({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="settings-group-box">
      {title && <h2>{title}</h2>}
      {children}
    </section>
  );
}

/* ---------- Voice & video: tests ---------- */

/** "Let's check": shows how loud your mic is and plays it back so you can hear yourself. */
export function MicTest() {
  const { t } = useT();
  const v = useVoice();
  const s = v.settings;
  const [on, setOn] = useState(false);
  const [level, setLevel] = useState(0);
  const [error, setError] = useState("");
  const audioRef = useRef<HTMLAudioElement>(null);
  useEffect(() => {
    if (!on) return;
    let stream: MediaStream | null = null;
    let ctx: AudioContext | null = null;
    let raf = 0;
    let stopped = false;
    navigator.mediaDevices
      .getUserMedia({
        audio: {
          deviceId: s.inputId !== "default" ? { exact: s.inputId } : undefined,
          noiseSuppression: s.noiseSuppression,
          echoCancellation: s.echoCancellation,
          autoGainControl: s.autoGainControl,
        },
      })
      .then((st) => {
        if (stopped) return st.getTracks().forEach((x) => x.stop());
        stream = st;
        ctx = new AudioContext();
        const src = ctx.createMediaStreamSource(st);
        const an = ctx.createAnalyser();
        an.fftSize = 512;
        src.connect(an);
        const buf = new Uint8Array(an.fftSize);
        const tick = () => {
          an.getByteTimeDomainData(buf);
          let peak = 0;
          for (const b of buf) peak = Math.max(peak, Math.abs(b - 128));
          setLevel(Math.min(1, peak / 64));
          raf = requestAnimationFrame(tick);
        };
        tick();
        // Play yourself back through the chosen speakers.
        const el = audioRef.current;
        if (el) {
          el.srcObject = st;
          const sink = (el as HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> }).setSinkId;
          if (sink && s.outputId !== "default") sink.call(el, s.outputId).catch(() => {});
          el.play().catch(() => {});
        }
      })
      .catch((e) => {
        setError(String((e as Error).message ?? e));
        setOn(false);
      });
    return () => {
      stopped = true;
      cancelAnimationFrame(raf);
      stream?.getTracks().forEach((x) => x.stop());
      ctx?.close().catch(() => {});
      setLevel(0);
    };
  }, [on, s.inputId, s.outputId, s.noiseSuppression, s.echoCancellation, s.autoGainControl]);
  return (
    <div className="stack">
      <p className="muted small">{t("common.vsettings.mic_test_hint")}</p>
      <div className="row mic-test">
        <button className={on ? "danger" : "primary"} onClick={() => { setError(""); setOn(!on); }}>
          {on ? t("common.vsettings.stop_test") : t("common.vsettings.lets_check")}
        </button>
        <div className="level-meter" role="meter" aria-label={t("common.vsettings.mic_level")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(level * 100)}>
          {Array.from({ length: 24 }, (_, i) => (
            <span key={i} className={i / 24 < level ? "lit" : ""} />
          ))}
        </div>
      </div>
      {v.room && on && <p className="muted small">{t("common.vsettings.in_call_note")}</p>}
      {error && <p className="error small" role="alert">{error}</p>}
      <audio ref={audioRef} hidden />
      <div className="row">
        <button onClick={() => playSound("default:chime", 0.8)}>{t("common.vsettings.test_speakers")}</button>
      </div>
    </div>
  );
}

/** Pick a camera and see a preview. */
export function CameraTest() {
  const { t } = useT();
  const v = useVoice();
  const [cams, setCams] = useState<MediaDeviceInfo[]>([]);
  const [on, setOn] = useState(false);
  const [error, setError] = useState("");
  const videoRef = useRef<HTMLVideoElement>(null);
  const cameraId = v.settings.cameraId ?? "default";
  useEffect(() => {
    navigator.mediaDevices
      ?.enumerateDevices()
      .then((d) => setCams(d.filter((x) => x.kind === "videoinput")))
      .catch(() => {});
  }, [on]);
  useEffect(() => {
    if (!on) return;
    let stream: MediaStream | null = null;
    let stopped = false;
    navigator.mediaDevices
      .getUserMedia({ video: cameraId !== "default" ? { deviceId: { exact: cameraId } } : true })
      .then((st) => {
        if (stopped) return st.getTracks().forEach((x) => x.stop());
        stream = st;
        if (videoRef.current) videoRef.current.srcObject = st;
      })
      .catch((e) => {
        setError(String((e as Error).message ?? e));
        setOn(false);
      });
    return () => {
      stopped = true;
      stream?.getTracks().forEach((x) => x.stop());
    };
  }, [on, cameraId]);
  return (
    <div className="stack">
      <label>
        {t("common.vsettings.camera")}
        <select value={cameraId} onChange={(e) => v.updateSettings({ cameraId: e.target.value })}>
          <option value="default">{t("common.vsettings.default_camera")}</option>
          {cams.filter((c) => c.deviceId && c.deviceId !== "default").map((c) => (
            <option key={c.deviceId} value={c.deviceId}>{c.label || c.deviceId}</option>
          ))}
        </select>
      </label>
      <div className="camera-preview">
        {on ? (
          <video ref={videoRef} autoPlay playsInline muted />
        ) : (
          <div className="camera-off">
            <VideoOff aria-hidden="true" />
          </div>
        )}
      </div>
      <div className="row">
        <button className={on ? "danger" : "primary"} onClick={() => { setError(""); setOn(!on); }}>
          <Video aria-hidden="true" /> {on ? t("common.vsettings.stop_camera") : t("common.vsettings.test_camera")}
        </button>
      </div>
      {error && <p className="error small" role="alert">{error}</p>}
    </div>
  );
}

/* ---------- Chat ---------- */

export function ChatSection() {
  const { t } = useT();
  const { settings, update } = useSettings();
  return (
    <div className="stack">
      <Group title={t("common.csettings.media")}>
        <Toggle label={t("common.usettings.show_embeds")} hint={t("common.usettings.show_embeds_hint")} checked={settings.show_embeds} onChange={(v) => update({ show_embeds: v })} />
      </Group>
      <Group title={t("common.csettings.reactions")}>
        <Toggle label={t("common.csettings.show_reactions")} hint={t("common.csettings.show_reactions_hint")} checked={settings.show_reactions !== false} onChange={(v) => update({ show_reactions: v })} />
      </Group>
      <Group title={t("common.csettings.spoilers")}>
        <Toggle label={t("common.csettings.reveal_spoilers")} hint={t("common.csettings.reveal_spoilers_hint")} checked={!!settings.reveal_spoilers} onChange={(v) => update({ reveal_spoilers: v })} />
      </Group>
    </div>
  );
}

/* ---------- Streamer mode ---------- */

export function StreamerSection() {
  const { t } = useT();
  const { settings, update } = useSettings();
  return (
    <div className="stack">
      <p className="muted">{t("common.streamer.intro")}</p>
      <Group>
        <Toggle label={t("common.streamer.enable")} checked={!!settings.streamer_mode} onChange={(v) => update({ streamer_mode: v })} />
      </Group>
      <ul className="muted small bullet-list">
        <li>{t("common.streamer.hides_email")}</li>
        <li>{t("common.streamer.hides_invites")}</li>
        <li>{t("common.streamer.mutes_notifications")}</li>
      </ul>
    </div>
  );
}

/* ---------- Advanced ---------- */

export function AdvancedSection() {
  const { t } = useT();
  const { settings, update } = useSettings();
  return (
    <div className="stack">
      <Group>
        <Toggle label={t("common.advanced.developer_mode")} hint={t("common.advanced.developer_mode_hint")} checked={!!settings.developer_mode} onChange={(v) => update({ developer_mode: v })} />
      </Group>
    </div>
  );
}

/* ---------- Billing and subscriptions ---------- */

export function SubscriptionsSection() {
  const { t } = useT();
  return (
    <div className="stack">
      <div className="free-banner">
        <Sparkles aria-hidden="true" />
        <div>
          <strong>{t("common.billing.free_title")}</strong>
          <p className="small">{t("common.billing.free_body")}</p>
        </div>
      </div>
      <Group title={t("common.billing.your_subscriptions")}>
        <div className="empty-state">
          <Gift aria-hidden="true" />
          <p>{t("common.billing.no_subscriptions")}</p>
        </div>
      </Group>
      <Group title={t("common.billing.server_supports")}>
        <p className="muted small">{t("common.billing.server_supports_hint")}</p>
      </Group>
    </div>
  );
}

export function BillingSection() {
  const { t } = useT();
  return (
    <div className="stack">
      <p className="muted">{t("common.billing.billing_intro")}</p>
      <Group title={t("common.billing.payment_methods")}>
        <div className="empty-state">
          <CreditCard aria-hidden="true" />
          <p>{t("common.billing.no_payment_methods")}</p>
        </div>
      </Group>
      <Group title={t("common.billing.history")}>
        <div className="empty-state">
          <Receipt aria-hidden="true" />
          <p>{t("common.billing.no_history")}</p>
        </div>
      </Group>
    </div>
  );
}
