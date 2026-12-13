"use client";

import { useEffect, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { channelPrefs, serverPrefs } from "@/lib/notify";
import { useSettings } from "@/lib/settings";
import type { Channel, NotifyLevel, NotifyOverride, Server } from "@/lib/types";
import { useApp } from "./AppContext";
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

/** Your nickname in one server. */
export function NicknameModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const [nick, setNick] = useState(server.member?.nickname ?? "");
  const [error, setError] = useState("");
  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api("PATCH", `/servers/${server.id}/members/@me`, { nickname: nick.trim() });
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    }
  };
  return (
    <Modal title={t("common.notify.server_profile")} onClose={onClose}>
      <form className="stack" onSubmit={save}>
        <p className="muted small">{t("common.notify.nickname_hint")}</p>
        <label>
          {t("common.notify.nickname")}
          <input value={nick} maxLength={32} placeholder={state.me?.display_name || state.me?.username} onChange={(e) => setNick(e.target.value)} autoFocus />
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
          <button className="primary">{t("common.usettings.save")}</button>
        </div>
      </form>
    </Modal>
  );
}
