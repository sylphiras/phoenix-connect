"use client";

import { useEffect, useState, useSyncExternalStore } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { useVoice } from "@/lib/voice";
import {
  cacheVersion,
  decryptFile,
  decryptedMessage,
  devicesChanged,
  ensureDevice,
  forgetDevice,
  myDeviceId,
  onSignal,
  safetyNumber,
  setVerified,
  subscribe,
  verifiedState,
  type Decrypted,
  type Device,
  type EncryptedFile,
} from "@/lib/e2ee";
import { displayName, type Attachment, type Channel, type Message } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Markdown } from "./Markdown";
import { Attachments } from "./MessageExtras";
import { Modal } from "./Modal";
import { AlertTriangle, BadgeCheck, Laptop, Lock, LockOpen, ShieldAlert, Timer, X } from "lucide-react";

export const DISAPPEAR_CHOICES = [0, 300, 3600, 28_800, 86_400, 604_800, 2_592_000];

/** "5 minutes", "1 day", ... for a disappearing-message timer. */
export function useDurationLabel() {
  const { t } = useT();
  return (secs: number) => {
    if (!secs) return t("privacy.disappear.off");
    if (secs < 3600) return t("privacy.duration.minutes", { count: secs / 60 });
    if (secs < 86_400) return t("privacy.duration.hours", { count: secs / 3600 });
    if (secs < 604_800) return t("privacy.duration.days", { count: secs / 86_400 });
    if (secs < 2_592_000) return t("privacy.duration.weeks", { count: secs / 604_800 });
    return t("privacy.duration.days", { count: secs / 86_400 });
  };
}

/** Re-render when the decrypted-message cache changes. */
function useE2eeVersion() {
  return useSyncExternalStore(subscribe, cacheVersion, () => 0);
}

export function useDecrypted(m: Message): Decrypted | null {
  const { state } = useApp();
  useE2eeVersion();
  if (!m.e2ee) return null;
  return decryptedMessage(m, state.me?.id);
}

/** The body of an end-to-end encrypted message. */
export function EncryptedContent({ message: m, pendingText }: { message: Message; pendingText?: string }) {
  const { t } = useT();
  const d = useDecrypted(m);
  if (!d || d.status === "pending") {
    return <div className="message-content muted e2ee-note">{pendingText ?? t("privacy.decrypting")}</div>;
  }
  if (d.status === "not_for_device") {
    return (
      <div className="message-content muted e2ee-note">
        <Lock aria-hidden="true" /> {t("privacy.not_for_device")}
      </div>
    );
  }
  if (d.status === "failed") {
    return (
      <div className="message-content error e2ee-note">
        <ShieldAlert aria-hidden="true" /> {t("privacy.failed")}
      </div>
    );
  }
  const text = d.payload.t ?? "";
  return (
    <>
      {text && (
        <div className="message-content">
          <Markdown text={text} jumbo />
          {m.edited_at && <span className="muted edited"> {t("common.chat.edited")}</span>}
          {!d.verified && (
            <span className="e2ee-unverified" title={t("privacy.unsigned_hint")}>
              {" "}
              <AlertTriangle aria-label={t("privacy.unsigned")} />
            </span>
          )}
        </div>
      )}
      {d.payload.files?.length ? <EncryptedFiles message={m} files={d.payload.files} /> : null}
    </>
  );
}

function EncryptedFiles({ message: m, files }: { message: Message; files: EncryptedFile[] }) {
  const { t } = useT();
  const [items, setItems] = useState<Attachment[] | null>(null);
  const [error, setError] = useState(false);
  useEffect(() => {
    let cancelled = false;
    Promise.all(
      files.map(async (f) => {
        const stored = m.attachments.find((a) => a.id === f.id);
        if (!stored) throw new Error("missing");
        const url = await decryptFile(stored.url, f);
        return { ...stored, url, filename: f.name, content_type: f.type || "application/octet-stream", size: f.size } as Attachment;
      }),
    )
      .then((list) => !cancelled && setItems(list))
      .catch(() => !cancelled && setError(true));
    return () => {
      cancelled = true;
    };
  }, [m, files]);
  if (error) return <p className="error small">{t("privacy.file_failed")}</p>;
  if (!items) return <p className="muted small">{t("privacy.decrypting_files")}</p>;
  return <Attachments items={items} />;
}

/** A note in the chat when someone changes encryption or disappearing messages. */
export function PrivacyChangeNote({ message: m }: { message: Message }) {
  const { t } = useT();
  const label = useDurationLabel();
  let change: { e2ee?: boolean; disappear_seconds?: number } = {};
  try {
    change = JSON.parse(m.content);
  } catch {}
  const who = displayName(m.author);
  const lines: string[] = [];
  if (change.e2ee !== undefined) lines.push(t(change.e2ee ? "privacy.note.e2ee_on" : "privacy.note.e2ee_off", { name: who }));
  if (change.disappear_seconds !== undefined)
    lines.push(
      change.disappear_seconds
        ? t("privacy.note.disappear_on", { name: who, time: label(change.disappear_seconds) })
        : t("privacy.note.disappear_off", { name: who }),
    );
  return (
    <div className="join-message">
      {change.e2ee !== undefined ? <Lock aria-hidden="true" /> : <Timer aria-hidden="true" />}
      <span>{lines.join(" ")}</span>
      <time className="muted" dateTime={m.created_at}>
        {new Date(m.created_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}
      </time>
    </div>
  );
}

/** Small timer shown on disappearing messages. */
export function ExpiryBadge({ at }: { at: string }) {
  const { t } = useT();
  return (
    <span className="expiry-badge muted" title={t("privacy.disappears_at", { time: new Date(at).toLocaleString() })}>
      <Timer aria-label={t("privacy.disappears_at", { time: new Date(at).toLocaleString() })} />
    </span>
  );
}

/** Lock or timer button in a chat header that opens the chat's privacy settings. */
export function PrivacyButton({ channel, canManage }: { channel: Channel; canManage: boolean }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const isPrivate = !channel.server_id;
  if (!isPrivate && !canManage && !channel.disappear_seconds) return null;
  const Icon = channel.e2ee ? Lock : channel.disappear_seconds ? Timer : isPrivate ? LockOpen : Timer;
  const label = channel.e2ee ? t("privacy.encrypted") : t("privacy.settings");
  return (
    <>
      <button className={`icon-button ${channel.e2ee ? "e2ee-on" : ""}`} onClick={() => setOpen(true)} title={label} aria-label={label}>
        <Icon />
      </button>
      {open && <PrivacyModal channel={channel} canManage={canManage || isPrivate} onClose={() => setOpen(false)} />}
    </>
  );
}

function PrivacyModal({ channel, canManage, onClose }: { channel: Channel; canManage: boolean; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const label = useDurationLabel();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const isPrivate = !channel.server_id;
  const save = async (body: { e2ee?: boolean; disappear_seconds?: number }) => {
    setBusy(true);
    setError("");
    try {
      await api("PATCH", `/channels/${channel.id}/privacy`, body);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const others = (channel.recipients ?? []).filter((u) => u.id !== state.me?.id);
  return (
    <Modal title={t("privacy.settings")} onClose={onClose}>
      <div className="stack">
        {isPrivate && (channel.type === 1 || channel.type === 3) && (
          <section className="stack">
            <h3>{t("privacy.e2ee_title")}</h3>
            <p className="muted small">{t(channel.e2ee ? "privacy.e2ee_on_hint" : "privacy.e2ee_off_hint")}</p>
            <label className="switch-row">
              <span>
                <span className="switch-label">{t("privacy.e2ee_toggle")}</span>
              </span>
              <input type="checkbox" role="switch" className="switch" checked={!!channel.e2ee} disabled={busy} onChange={(e) => save({ e2ee: e.target.checked })} />
            </label>
          </section>
        )}
        <section className="stack">
          <h3>{t("privacy.disappear.title")}</h3>
          <p className="muted small">{t("privacy.disappear.hint")}</p>
          <select
            value={channel.disappear_seconds ?? 0}
            disabled={busy || !canManage}
            onChange={(e) => save({ disappear_seconds: Number(e.target.value) })}
            aria-label={t("privacy.disappear.title")}
          >
            {DISAPPEAR_CHOICES.map((s) => (
              <option key={s} value={s}>
                {label(s)}
              </option>
            ))}
          </select>
        </section>
        {error && <p className="error" role="alert">{error}</p>}
        {channel.e2ee && others.length > 0 && (
          <section className="stack">
            <h3>{t("privacy.safety.title")}</h3>
            <p className="muted small">{t("privacy.safety.hint")}</p>
            {others.map((u) => (
              <SafetyNumber key={u.id} userId={u.id} name={displayName(u)} user={u} />
            ))}
          </section>
        )}
      </div>
    </Modal>
  );
}

function SafetyNumber({ userId, name, user }: { userId: string; name: string; user: Parameters<typeof Avatar>[0]["user"] }) {
  const { t } = useT();
  const { state } = useApp();
  const me = state.me?.id ?? "";
  useE2eeVersion();
  const [number, setNumber] = useState<string | null>(null);
  const [error, setError] = useState(false);
  useEffect(() => {
    safetyNumber(me, userId)
      .then(setNumber)
      .catch(() => setError(true));
  }, [me, userId]);
  if (error) return <p className="error small">{t("privacy.safety.failed")}</p>;
  if (!number) return <p className="muted small">…</p>;
  const st = verifiedState(me, userId, number);
  return (
    <div className="safety-number">
      <div className="row">
        <Avatar user={user} size={24} />
        <strong className="grow">{name}</strong>
        {st === "verified" && (
          <span className="success small">
            <BadgeCheck aria-hidden="true" /> {t("privacy.safety.verified")}
          </span>
        )}
        {st === "changed" && (
          <span className="error small">
            <AlertTriangle aria-hidden="true" /> {t("privacy.safety.changed")}
          </span>
        )}
      </div>
      <code className="safety-digits" aria-label={t("privacy.safety.number_for", { name })}>
        {number}
      </code>
      <div className="row">
        {st === "verified" ? (
          <button onClick={() => setVerified(me, userId, null)}>{t("privacy.safety.unverify")}</button>
        ) : (
          <button className="primary" onClick={() => setVerified(me, userId, number)}>
            {t("privacy.safety.mark_verified")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Keeps this device's keys registered and reacts to key events. Renders a notice when a new device is added. */
export function E2eeEffects() {
  const { t } = useT();
  const { state } = useApp();
  const voice = useVoice();
  const me = state.me?.id;
  const [added, setAdded] = useState<{ id: string; name: string } | null>(null);
  useEffect(() => {
    if (me) ensureDevice(me);
  }, [me]);
  const inCall = voice.channelId;
  useEffect(() => {
    const on = (e: Event) => {
      const ev = (e as CustomEvent<{ t: string; d: any }>).detail;
      if (!me) return;
      if (ev.t === "USER_DEVICES_UPDATE") devicesChanged();
      // Wait for our own registration, so this device's own announcement isn't mistaken for a new one.
      if (ev.t === "DEVICE_ADDED") ensureDevice(me).then((d) => d && ev.d.id !== d.deviceId && setAdded({ id: ev.d.id, name: ev.d.name }));
      if (ev.t === "DEVICE_REMOVED" && ev.d.id === myDeviceId()) {
        forgetDevice(me).then(() => ensureDevice(me));
      }
      if (ev.t === "E2EE_SIGNAL") onSignal(ev.d, me, inCall).catch(() => {});
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [me, inCall]);
  if (!added) return null;
  return (
    <div className="device-toast" role="alert">
      <Laptop aria-hidden="true" />
      <span className="grow">{t("privacy.device_added", { name: added.name })}</span>
      <button
        className="danger"
        onClick={() => {
          api("DELETE", `/users/@me/devices/${added.id}`).catch(() => {});
          setAdded(null);
        }}
      >
        {t("privacy.device_remove")}
      </button>
      <button className="icon-button" onClick={() => setAdded(null)} aria-label={t("privacy.dismiss")}>
        <X />
      </button>
    </div>
  );
}

/** Settings: the encryption keys of each device on this account. */
export function DeviceKeysSection() {
  const { t } = useT();
  const { state } = useApp();
  const [list, setList] = useState<Device[] | null>(null);
  const load = () => api<Device[]>("GET", "/users/@me/devices").then(setList).catch(() => setList([]));
  useEffect(() => {
    load();
    const on = (e: Event) => {
      const ev = (e as CustomEvent<{ t: string }>).detail;
      if (ev.t === "USER_DEVICES_UPDATE" || ev.t === "DEVICE_ADDED" || ev.t === "DEVICE_REMOVED") load();
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, []);
  const mine = myDeviceId();
  return (
    <section className="settings-group-box">
      <h2>{t("privacy.keys.title")}</h2>
      <p className="muted small">{t("privacy.keys.hint")}</p>
      <ul className="settings-list">
        {(list ?? []).map((d) => (
          <li key={d.id}>
            <span className="device-icon" aria-hidden="true">
              <Lock />
            </span>
            <span className="grow">
              <strong>{d.name}</strong>
              <span className="muted small block">
                {d.id === mine
                  ? t("privacy.keys.this_device")
                  : t("privacy.keys.last_seen", { when: new Date(d.last_seen_at ?? d.created_at).toLocaleString() })}
              </span>
            </span>
            {d.id !== mine && (
              <button
                className="icon-button"
                title={t("privacy.device_remove")}
                aria-label={t("privacy.device_remove")}
                onClick={() => api("DELETE", `/users/@me/devices/${d.id}`).then(load).catch(() => {})}
              >
                <X />
              </button>
            )}
          </li>
        ))}
      </ul>
      {state.me && list && !list.some((d) => d.id === mine) && <p className="muted small">{t("privacy.keys.unsupported")}</p>}
    </section>
  );
}
