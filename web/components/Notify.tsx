"use client";

import { useEffect, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { channelPrefs, serverPrefs } from "@/lib/notify";
import { uploadMedia, useSettings } from "@/lib/settings";
import { has, Perm, type Channel, type NotifyLevel, type NotifyOverride, type Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { Bell, BellOff } from "lucide-react";

const LEVELS: NotifyLevel[] = ["all", "mentions", "none"];

function useOverride(id: string) {
  const { settings, update } = useSettings();
  const all = settings.notification_overrides ?? {};
  const set = (patch: Partial<NotifyOverride>) => {
    const next = { ...all, [id]: { ...all[id], ...patch } };
    // Drop empty entries so the settings stay small.
    const o = next[id];
    if (!o.level && !o.muted && !o.suppress_everyone) delete next[id];
    update({ notification_overrides: next });
  };
  return set;
}

export function ServerNotifyModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const p = serverPrefs(state, server.id);
  const set = useOverride(server.id);
  return (
    <Modal title={t("common.notify.server_title", { name: server.name })} onClose={onClose}>
      <div className="stack">
        <label className="switch-row">
          <span>
            <span className="switch-label">{t("common.notify.mute_server")}</span>
            <span className="switch-hint">{t("common.notify.mute_server_hint")}</span>
          </span>
          <input type="checkbox" role="switch" className="switch" checked={p.muted} onChange={(e) => set({ muted: e.target.checked })} />
        </label>
        <fieldset className="radio-cards">
          <legend className="label-text">{t("common.notify.level")}</legend>
          {LEVELS.map((l) => (
            <label key={l} className={`radio-card ${p.level === l ? "active" : ""}`}>
              <input type="radio" name="server-level" checked={p.level === l} onChange={() => set({ level: l })} />
              <span>{t(`common.notify.level_${l}`)}</span>
            </label>
          ))}
        </fieldset>
        <label className="switch-row">
          <span>
            <span className="switch-label">{t("common.notify.suppress_everyone")}</span>
          </span>
          <input type="checkbox" role="switch" className="switch" checked={p.suppress_everyone} onChange={(e) => set({ suppress_everyone: e.target.checked })} />
        </label>
        <button className="primary" onClick={onClose}>
          {t("common.usettings.done")}
        </button>
      </div>
    </Modal>
  );
}

/** Bell in the channel header: mute the channel or pick how it notifies you. */
export function ChannelNotifyButton({ channel }: { channel: Channel }) {
  const { t } = useT();
  const { state } = useApp();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const p = channelPrefs(state, channel.id, channel.server_id);
  const set = useOverride(channel.id);
  useEffect(() => {
    if (!open) return;
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", click);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", click);
      window.removeEventListener("keydown", key);
    };
  }, [open]);
  return (
    <div className="pins-anchor" ref={ref}>
      <button className={`icon-button ${p.muted ? "on" : ""}`} onClick={() => setOpen(!open)} aria-expanded={open} title={t("common.notify.channel_title")} aria-label={t("common.notify.channel_title")}>
        {p.muted ? <BellOff /> : <Bell />}
      </button>
      {open && (
        <div className="popover-panel notify-popover" role="dialog" aria-label={t("common.notify.channel_title")}>
          <div className="stack notify-body">
            <label className="switch-row">
              <span className="switch-label">{t("common.notify.mute_channel")}</span>
              <input type="checkbox" role="switch" className="switch" checked={!!state.me?.settings?.notification_overrides?.[channel.id]?.muted} onChange={(e) => set({ muted: e.target.checked })} />
            </label>
            {channel.server_id && (
              <fieldset className="radio-cards">
                <legend className="label-text">{t("common.notify.level")}</legend>
                <label className={`radio-card ${!p.ownLevel ? "active" : ""}`}>
                  <input type="radio" name="channel-level" checked={!p.ownLevel} onChange={() => set({ level: null })} />
                  <span>
                    {t("common.notify.use_server")}
                    <span className="switch-hint">{t(`common.notify.level_${serverPrefs(state, channel.server_id).level}`)}</span>
                  </span>
                </label>
                {LEVELS.map((l) => (
                  <label key={l} className={`radio-card ${p.ownLevel === l ? "active" : ""}`}>
                    <input type="radio" name="channel-level" checked={p.ownLevel === l} onChange={() => set({ level: l })} />
                    <span>{t(`common.notify.level_${l}`)}</span>
                  </label>
                ))}
              </fieldset>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

/** Your profile in one server: nickname, avatar, banner, bio and pronouns just for here. */
export function NicknameModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const m = server.member;
  const me = state.me;
  const [nick, setNick] = useState(m?.nickname ?? "");
  const [avatar, setAvatar] = useState(m?.avatar_url ?? "");
  const [banner, setBanner] = useState(m?.banner_url ?? "");
  const [bio, setBio] = useState(m?.bio ?? "");
  const [pronouns, setPronouns] = useState(m?.pronouns ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const canNick = has(server.permissions, Perm.CHANGE_NICKNAME);
  const upload = (set: (v: string) => void) => async (e: React.ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0];
    e.target.value = "";
    if (!f) return;
    setBusy(true);
    try {
      set(await uploadMedia(f));
    } catch (err) {
      setError(String((err as Error).message ?? err));
    } finally {
      setBusy(false);
    }
  };
  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api("PATCH", `/servers/${server.id}/members/@me`, {
        ...(canNick ? { nickname: nick.trim() } : {}),
        avatar_url: avatar,
        banner_url: banner,
        bio: bio.trim(),
        pronouns: pronouns.trim(),
      });
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    }
  };
  return (
    <Modal title={t("common.notify.server_profile")} onClose={onClose}>
      <form className="stack server-profile-form" onSubmit={save}>
        <p className="muted small">{t("common.server_profile.hint", { server: server.name })}</p>
        <div className="server-profile-preview" style={{ backgroundImage: banner || me?.banner_url ? `url(${banner || me?.banner_url})` : undefined }}>
          <Avatar user={me} size={72} src={avatar || null} decorate />
        </div>
        <div className="row wrap">
          <label className="button-like">
            {t("common.server_profile.change_avatar")}
            <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" hidden onChange={upload(setAvatar)} />
          </label>
          {avatar && <button type="button" onClick={() => setAvatar("")}>{t("common.server_profile.reset_avatar")}</button>}
          <label className="button-like">
            {t("common.server_profile.change_banner")}
            <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" hidden onChange={upload(setBanner)} />
          </label>
          {banner && <button type="button" onClick={() => setBanner("")}>{t("common.server_profile.reset_banner")}</button>}
        </div>
        {canNick && (
          <label>
            {t("common.notify.nickname")}
            <input value={nick} maxLength={32} placeholder={me?.display_name || me?.username} onChange={(e) => setNick(e.target.value)} autoFocus />
          </label>
        )}
        <label>
          {t("common.server_profile.pronouns")}
          <input value={pronouns} maxLength={40} placeholder={me?.pronouns ?? ""} onChange={(e) => setPronouns(e.target.value)} />
        </label>
        <label>
          {t("common.server_profile.bio")}
          <textarea value={bio} maxLength={512} rows={3} placeholder={me?.bio ?? ""} onChange={(e) => setBio(e.target.value)} />
        </label>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row end">
          <button type="button" onClick={onClose}>
            {t("common.usettings.cancel")}
          </button>
          <button className="primary" disabled={busy}>{t("common.usettings.save")}</button>
        </div>
      </form>
    </Modal>
  );
}
