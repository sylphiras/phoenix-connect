"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { uploadMedia, useSettings } from "@/lib/settings";
import { audioDuration, DEFAULT_SOUNDS, playSound } from "@/lib/sounds";
import { useVoice } from "@/lib/voice";
import { has, Perm, type Server, type SoundboardSound, type Sticker, type StickerItem } from "@/lib/types";
import { useApp } from "./AppContext";
import { ServerIcon } from "./Avatar";
import { AudioLines, Play, Sticker as StickerIcon, Volume2, X } from "lucide-react";
import { Logo } from "./Logo";

export const stickerUrl = (id: string) => `/api/v1/stickers/${id}`;

/** Stickers from every server you're in, the current one first. Sending any of them is free. */
export function allStickers(servers: Record<string, Server>, first?: Server | null) {
  const list = Object.values(servers).filter((s) => s.stickers?.length);
  if (first) list.sort((a, b) => (a.id === first.id ? -1 : b.id === first.id ? 1 : 0));
  return list.map((server) => ({ server, stickers: server.stickers! }));
}

/** A sticker in a message: big, no bubble, like Discord. */
export function StickerView({ item }: { item: StickerItem }) {
  return (
    <div className="sticker-message">
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img src={item.url || stickerUrl(item.id)} alt={item.name} title={item.name} width={160} height={160} loading="lazy" draggable={false} />
    </div>
  );
}

/** The sticker picker, opened from the composer. */
export function StickerPicker({ server, onPick, onClose }: { server: Server | null; onPick: (s: Sticker) => void; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const [query, setQuery] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const groups = useMemo(() => allStickers(state.servers, server), [state.servers, server]);
  const q = query.trim().toLowerCase();
  const shown = groups
    .map((g) => ({ ...g, stickers: q ? g.stickers.filter((s) => s.name.toLowerCase().includes(q) || s.tags.includes(q) || (s.description ?? "").toLowerCase().includes(q)) : g.stickers }))
    .filter((g) => g.stickers.length);
  useClickAway(ref, onClose);
  return (
    <div className="emoji-panel sticker-panel composer-picker" ref={ref} role="dialog" aria-label={t("common.stickers.title")}>
      <div className="emoji-top">
        <input autoFocus value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("common.stickers.search")} aria-label={t("common.stickers.search")} />
      </div>
      <div className="emoji-scroll">
        {shown.length === 0 && (
          <div className="empty-state small">
            <StickerIcon aria-hidden="true" />
            <p className="muted">{groups.length ? t("common.stickers.none_found") : t("common.stickers.none")}</p>
          </div>
        )}
        {shown.map(({ server: s, stickers }) => (
          <section key={s.id}>
            <h4 className="emoji-group-title">
              <ServerIcon name={s.name} icon={s.icon_url} size={16} /> {s.name}
            </h4>
            <div className="sticker-grid">
              {stickers.map((st) => (
                <button key={st.id} className="sticker-cell" onClick={() => onPick(st)} title={st.name} aria-label={st.name}>
                  {/* eslint-disable-next-line @next/next/no-img-element */}
                  <img src={stickerUrl(st.id)} alt="" loading="lazy" />
                </button>
              ))}
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}

function useClickAway(ref: React.RefObject<HTMLElement | null>, onClose: () => void) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && onClose();
    window.addEventListener("keydown", key, true);
    const timer = setTimeout(() => window.addEventListener("mousedown", click));
    return () => {
      clearTimeout(timer);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("mousedown", click);
    };
  }, [ref, onClose]);
}

/* ---------- Soundboard ---------- */

const userVolume = (v: number | undefined) => (typeof v === "number" ? v : 0.6);

/** Plays soundboard sounds others send in your call, and your entrance sound when you join. */
export function SoundboardEffects() {
  const { state } = useApp();
  const { settings } = useSettings();
  const voice = useVoice();
  // Only the device that's actually in the call plays sounds, not your other tabs or devices.
  const here = () => ({ deaf: voice.deafened, volume: userVolume(settings.soundboard?.volume), channel: voice.room ? voice.channelId : null });
  const live = useRef(here());
  live.current = here();
  useEffect(() => {
    const on = (e: Event) => {
      const { t, d } = (e as CustomEvent<{ t: string; d: { sound_id: string; sound_volume: number; sound_url?: string | null; user_id: string; emoji?: string | null; sound_name?: string; channel_id: string } }>).detail;
      if (t !== "VOICE_CHANNEL_EFFECT_SEND" || live.current.deaf || live.current.channel !== d.channel_id) return;
      playSound(d.sound_id, d.sound_volume * live.current.volume, d.sound_url);
      window.dispatchEvent(new CustomEvent("phoenix:sound", { detail: d }));
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, []);

  // Entrance sound: a moment after you join a voice channel, so the call knows you're there.
  const entrance = settings.soundboard?.entrance;
  const joined = voice.channelId;
  useEffect(() => {
    if (!joined || !entrance || !voice.room) return;
    const timer = setTimeout(() => {
      api("POST", `/channels/${joined}/send-soundboard-sound`, { sound_id: entrance.sound_id, entrance: true }).catch(() => {});
    }, 900);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [joined, !!voice.room]);
  void state;
  return null;
}

/** Who just played what, for a little bubble on their tile in the call. */
export function useSoundBubbles() {
  const [bubbles, setBubbles] = useState<Record<string, { label: string; key: number }>>({});
  useEffect(() => {
    const on = (e: Event) => {
      const d = (e as CustomEvent<{ user_id: string; emoji?: string | null; sound_name?: string }>).detail;
      const key = Date.now();
      setBubbles((b) => ({ ...b, [d.user_id]: { label: d.emoji || d.sound_name || "", key } }));
      setTimeout(() => setBubbles((b) => (b[d.user_id]?.key === key ? (({ [d.user_id]: _, ...rest }) => rest)(b) : b)), 2500);
    };
    window.addEventListener("phoenix:sound", on);
    return () => window.removeEventListener("phoenix:sound", on);
  }, []);
  return bubbles;
}

function SoundGlyph({ emoji }: { emoji?: string | null }) {
  return emoji ? <span className="sound-emoji" aria-hidden="true">{emoji}</span> : <AudioLines aria-hidden="true" className="sound-emoji" />;
}

/** Every sound you can play: Phoenix's built-ins, then each server's, the current server first. */
export function useSoundGroups(first?: Server | null) {
  const { state } = useApp();
  return useMemo(() => {
    const servers = Object.values(state.servers).filter((s) => s.soundboard_sounds?.length);
    if (first) servers.sort((a, b) => (a.id === first.id ? -1 : b.id === first.id ? 1 : 0));
    return servers.map((server) => ({ server, sounds: server.soundboard_sounds! }));
  }, [state.servers, first]);
}

/** The soundboard button in the voice controls, with its panel. */
export function SoundboardButton() {
  const { t } = useT();
  const v = useVoice();
  const { state } = useApp();
  const [open, setOpen] = useState(false);
  const channel = v.channelId;
  const server = channel ? Object.values(state.servers).find((s) => s.channels.some((c) => c.id === channel)) ?? null : null;
  const allowed = !server || has(server.permissions, Perm.USE_SOUNDBOARD);
  if (!channel || !allowed) return null;
  return (
    <span className="soundboard-anchor">
      <button onClick={() => setOpen(!open)} aria-expanded={open} className={open ? "on" : ""} title={t("common.soundboard.title")} aria-label={t("common.soundboard.title")}>
        <AudioLines />
      </button>
      {open && <SoundboardPanel channelId={channel} server={server} onClose={() => setOpen(false)} />}
    </span>
  );
}

function SoundboardPanel({ channelId, server, onClose }: { channelId: string; server: Server | null; onClose: () => void }) {
  const { t } = useT();
  const v = useVoice();
  const groups = useSoundGroups(server);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  useClickAway(ref, onClose);
  const q = query.trim().toLowerCase();
  const match = (s: { name: string }) => !q || s.name.toLowerCase().includes(q);
  const play = (sound_id: string) => {
    setError("");
    api("POST", `/channels/${channelId}/send-soundboard-sound`, { sound_id }).catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  };
  const blocked = v.muted || v.deafened;
  return (
    <div className="soundboard-panel" ref={ref} role="dialog" aria-label={t("common.soundboard.title")}>
      <header>
        <strong>{t("common.soundboard.title")}</strong>
        <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("common.soundboard.search")} aria-label={t("common.soundboard.search")} />
      </header>
      {blocked && <p className="muted small soundboard-note">{t("common.soundboard.unmute_first")}</p>}
      {error && <p className="error small" role="alert">{error}</p>}
      <div className="soundboard-scroll">
        <section>
          <h4 className="emoji-group-title">
            <Logo size={16} /> {t("common.soundboard.phoenix_sounds")}
          </h4>
          <div className="sound-grid">
            {DEFAULT_SOUNDS.filter(match).map((s) => (
              <button key={s.sound_id} className="sound-cell" disabled={blocked} onClick={() => play(s.sound_id)}>
                <Volume2 aria-hidden="true" className="sound-emoji" /> <span className="truncate">{s.name}</span>
              </button>
            ))}
          </div>
        </section>
        {groups.map(({ server: s, sounds }) => {
          const list = sounds.filter(match);
          if (!list.length) return null;
          return (
            <section key={s.id}>
              <h4 className="emoji-group-title">
                <ServerIcon name={s.name} icon={s.icon_url} size={16} /> {s.name}
              </h4>
              <div className="sound-grid">
                {list.map((snd) => (
                  <button key={snd.sound_id} className="sound-cell" disabled={blocked} onClick={() => play(snd.sound_id)}>
                    <SoundGlyph emoji={snd.emoji} /> <span className="truncate">{snd.name}</span>
                  </button>
                ))}
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}

/** Settings > Voice: soundboard volume and your entrance sound. */
export function SoundboardSettings() {
  const { t } = useT();
  const { settings, update } = useSettings();
  const groups = useSoundGroups(null);
  const sb = settings.soundboard ?? {};
  const volume = userVolume(sb.volume);
  const all: { sound_id: string; name: string; emoji?: string | null; volume: number; url?: string }[] = [
    ...DEFAULT_SOUNDS.map((s) => ({ ...s, volume: 1 })),
    ...groups.flatMap((g) => g.sounds),
  ];
  const current = sb.entrance?.sound_id ?? "";
  return (
    <div className="stack">
      <label className="field">
        {t("common.soundboard.volume")}
        <input type="range" min={0} max={100} value={Math.round(volume * 100)} onChange={(e) => update({ soundboard: { ...sb, volume: Number(e.target.value) / 100 } })} aria-valuetext={`${Math.round(volume * 100)}%`} />
      </label>
      <label className="field">
        {t("common.soundboard.entrance")}
        <span className="muted small">{t("common.soundboard.entrance_hint")}</span>
        <div className="row">
          <select
            value={current}
            onChange={(e) => {
              const s = all.find((x) => x.sound_id === e.target.value);
              update({ soundboard: { ...sb, entrance: s ? { sound_id: s.sound_id, name: s.name, emoji: s.emoji ?? null } : null } });
            }}
          >
            <option value="">{t("common.soundboard.no_entrance")}</option>
            {all.map((s) => (
              <option key={s.sound_id} value={s.sound_id}>
                {s.emoji ? `${s.emoji} ` : ""}
                {s.name}
              </option>
            ))}
          </select>
          {current && (
            <button
              className="icon-button"
              onClick={() => {
                const s = all.find((x) => x.sound_id === current);
                playSound(current, (s?.volume ?? 1) * volume, s?.url);
              }}
              title={t("common.soundboard.preview")}
              aria-label={t("common.soundboard.preview")}
            >
              <Play />
            </button>
          )}
        </div>
      </label>
    </div>
  );
}

/* ---------- Server settings tabs ---------- */

export function StickersTab({ server }: { server: Server }) {
  const { t } = useT();
  const { dispatch } = useApp();
  const stickers = server.stickers ?? [];
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = useCallback(
    () =>
      api<Sticker[]>("GET", `/servers/${server.id}/stickers`)
        .then((list) => dispatch({ type: "dispatch", t: "SERVER_STICKERS_UPDATE", d: { server_id: server.id, stickers: list } }))
        .catch(() => {}),
    [server.id, dispatch],
  );
  const upload = async (files: FileList | null) => {
    if (!files?.length) return;
    setError("");
    setBusy(true);
    for (const f of Array.from(files).slice(0, 10)) {
      try {
        if (f.size > 512 * 1024) throw new Error(t("common.stickers.too_big", { name: f.name }));
        const url = await uploadMedia(f);
        const name = f.name.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ").trim().slice(0, 30).padEnd(2, "_");
        await api("POST", `/servers/${server.id}/stickers`, { name, url, tags: "" });
      } catch (e) {
        setError(e instanceof ApiError || e instanceof Error ? e.message : String(e));
      }
    }
    setBusy(false);
    refresh();
  };
  return (
    <div className="stack emoji-admin">
      <p className="muted small">{t("common.stickers.hint", { max: 60 })}</p>
      <div className="row">
        <label className="button-like primary">
          {busy ? t("common.usettings.uploading") : t("common.stickers.upload")}
          <input type="file" accept="image/png,image/gif,image/webp,image/apng" multiple hidden disabled={busy} onChange={(e) => { upload(e.target.files); e.target.value = ""; }} />
        </label>
        <span className="muted small">{t("common.emoji_admin.count", { count: stickers.length, max: 60 })}</span>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {stickers.length === 0 ? (
        <div className="empty-state">
          <StickerIcon aria-hidden="true" />
          <p>{t("common.stickers.none_server")}</p>
        </div>
      ) : (
        <div className="sticker-admin-grid">
          {stickers.map((s) => (
            <StickerCard key={s.id} server={server} sticker={s} onError={setError} />
          ))}
        </div>
      )}
    </div>
  );
}

function StickerCard({ server, sticker, onError }: { server: Server; sticker: Sticker; onError: (e: string) => void }) {
  const { t } = useT();
  const [name, setName] = useState(sticker.name);
  const [tags, setTags] = useState(sticker.tags);
  const [description, setDescription] = useState(sticker.description ?? "");
  useEffect(() => {
    setName(sticker.name);
    setTags(sticker.tags);
    setDescription(sticker.description ?? "");
  }, [sticker]);
  const save = () => {
    if (name === sticker.name && tags === sticker.tags && description === (sticker.description ?? "")) return;
    api("PATCH", `/servers/${server.id}/stickers/${sticker.id}`, { name, tags, description }).catch((e) => onError(e instanceof ApiError ? e.message : String(e)));
  };
  return (
    <div className="sticker-card">
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img src={stickerUrl(sticker.id)} alt="" />
      <input value={name} maxLength={30} onChange={(e) => setName(e.target.value)} onBlur={save} aria-label={t("common.stickers.name")} placeholder={t("common.stickers.name")} />
      <input value={tags} maxLength={20} onChange={(e) => setTags(e.target.value)} onBlur={save} aria-label={t("common.stickers.tag")} placeholder={t("common.stickers.tag")} />
      <input value={description} maxLength={100} onChange={(e) => setDescription(e.target.value)} onBlur={save} aria-label={t("common.stickers.description")} placeholder={t("common.stickers.description")} />
      <button className="icon-button danger sticker-delete" onClick={() => api("DELETE", `/servers/${server.id}/stickers/${sticker.id}`).catch(() => {})} aria-label={t("common.emoji_admin.delete", { name: sticker.name })} title={t("common.emoji_admin.delete", { name: sticker.name })}>
        <X />
      </button>
    </div>
  );
}

export function SoundsTab({ server }: { server: Server }) {
  const { t } = useT();
  const { dispatch } = useApp();
  const sounds = server.soundboard_sounds ?? [];
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = useCallback(
    () =>
      api<SoundboardSound[]>("GET", `/servers/${server.id}/soundboard-sounds`)
        .then((list) => dispatch({ type: "dispatch", t: "SOUNDBOARD_SOUNDS_UPDATE", d: { server_id: server.id, sounds: list } }))
        .catch(() => {}),
    [server.id, dispatch],
  );
  const upload = async (files: FileList | null) => {
    if (!files?.length) return;
    setError("");
    setBusy(true);
    for (const f of Array.from(files).slice(0, 10)) {
      try {
        if (f.size > 512 * 1024) throw new Error(t("common.soundboard.too_big", { name: f.name }));
        const duration = await audioDuration(f);
        if (!Number.isFinite(duration)) throw new Error(t("common.soundboard.unreadable", { name: f.name }));
        if (duration > 5.2) throw new Error(t("common.soundboard.too_long", { name: f.name }));
        const url = await uploadMedia(f, { duration });
        const name = f.name.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ").trim().slice(0, 32).padEnd(2, "_");
        await api("POST", `/servers/${server.id}/soundboard-sounds`, { name, url, volume: 1 });
      } catch (e) {
        setError(e instanceof ApiError || e instanceof Error ? e.message : String(e));
      }
    }
    setBusy(false);
    refresh();
  };
  return (
    <div className="stack emoji-admin">
      <p className="muted small">{t("common.soundboard.hint", { max: 48 })}</p>
      <div className="row">
        <label className="button-like primary">
          {busy ? t("common.usettings.uploading") : t("common.soundboard.upload")}
          <input type="file" accept="audio/mpeg,audio/ogg,audio/wav,audio/x-wav,.mp3,.ogg,.wav" multiple hidden disabled={busy} onChange={(e) => { upload(e.target.files); e.target.value = ""; }} />
        </label>
        <span className="muted small">{t("common.emoji_admin.count", { count: sounds.length, max: 48 })}</span>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {sounds.length === 0 ? (
        <div className="empty-state">
          <AudioLines aria-hidden="true" />
          <p>{t("common.soundboard.none_server")}</p>
        </div>
      ) : (
        <table className="emoji-table">
          <thead>
            <tr>
              <th />
              <th>{t("common.soundboard.name")}</th>
              <th>{t("common.soundboard.emoji")}</th>
              <th>{t("common.soundboard.sound_volume")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {sounds.map((s) => (
              <SoundRow key={s.sound_id} server={server} sound={s} onError={setError} />
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function SoundRow({ server, sound, onError }: { server: Server; sound: SoundboardSound; onError: (e: string) => void }) {
  const { t } = useT();
  const [name, setName] = useState(sound.name);
  const [emoji, setEmoji] = useState(sound.emoji ?? "");
  const [volume, setVolume] = useState(sound.volume);
  useEffect(() => {
    setName(sound.name);
    setEmoji(sound.emoji ?? "");
    setVolume(sound.volume);
  }, [sound]);
  const save = (patch: Record<string, unknown>) =>
    api("PATCH", `/servers/${server.id}/soundboard-sounds/${sound.sound_id}`, patch).catch((e) => onError(e instanceof ApiError ? e.message : String(e)));
  return (
    <tr>
      <td>
        <button className="icon-button" onClick={() => playSound(sound.sound_id, volume)} title={t("common.soundboard.preview")} aria-label={t("common.soundboard.preview")}>
          <Play />
        </button>
      </td>
      <td>
        <input value={name} maxLength={32} onChange={(e) => setName(e.target.value)} onBlur={() => name !== sound.name && save({ name })} aria-label={t("common.soundboard.name")} />
      </td>
      <td>
        <input className="emoji-input" value={emoji} maxLength={8} onChange={(e) => setEmoji(e.target.value)} onBlur={() => emoji !== (sound.emoji ?? "") && save({ emoji })} aria-label={t("common.soundboard.emoji")} />
      </td>
      <td>
        <input type="range" min={0} max={100} value={Math.round(volume * 100)} onChange={(e) => setVolume(Number(e.target.value) / 100)} onPointerUp={() => save({ volume })} onKeyUp={() => save({ volume })} aria-label={t("common.soundboard.sound_volume")} />
      </td>
      <td>
        <button className="icon-button danger" onClick={() => api("DELETE", `/servers/${server.id}/soundboard-sounds/${sound.sound_id}`).catch(() => {})} aria-label={t("common.emoji_admin.delete", { name: sound.name })} title={t("common.emoji_admin.delete", { name: sound.name })}>
          <X />
        </button>
      </td>
    </tr>
  );
}
