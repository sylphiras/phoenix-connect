"use client";

// Rich presence (what people are doing), connected accounts, and the desktop app's game settings.

import { useEffect, useMemo, useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import {
  activityVerbKey,
  invokeNative,
  isNative,
  nativeInfo,
  onNative,
  openExternal,
  setBadge,
  type Activity,
  type Connection,
  type NativeInfo,
  type RegisteredGame,
} from "@/lib/native";
import { useApp } from "./AppContext";
import { useVoice } from "@/lib/voice";
import { displayName } from "@/lib/types";
import { Gamepad2, Layers, Link2, Music, Plus, Radio, Trash2, Trophy, Tv, Unplug } from "lucide-react";

const SHARE_KEY = "phoenix_share_activity";

/** Whether this device shares detected games as your activity. */
export function shareActivity() {
  if (typeof localStorage === "undefined") return true;
  return localStorage.getItem(SHARE_KEY) !== "0";
}

function ActivityIcon({ type }: { type: number }) {
  const Icon = [Gamepad2, Radio, Music, Tv, Gamepad2, Trophy][type] ?? Gamepad2;
  return <Icon aria-hidden="true" className="activity-icon" />;
}

/** The activities to show for someone: theirs from presence, or what the profile fetch returned. */
export function useActivities(userId: string, fallback?: Activity[]) {
  const { state } = useApp();
  return (state.activities[userId] ?? fallback ?? []).filter((a) => a.type !== 4);
}

/** "Playing Factorio", short, for member lists and DMs. */
export function ActivityLine({ userId }: { userId: string }) {
  const { t } = useT();
  const [a] = useActivities(userId);
  if (!a) return null;
  return (
    <span className="activity-line truncate">
      {t(`common.activity.${activityVerbKey(a.type)}`, { name: a.name })}
    </span>
  );
}

function elapsed(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

function useNow(active: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [active]);
  return now;
}

function safeImage(url?: string) {
  return url && /^https:\/\//.test(url) ? url : undefined;
}

function ActivityCard({ a }: { a: Activity }) {
  const { t } = useT();
  const ts = a.timestamps;
  const now = useNow(!!ts?.start || !!ts?.end);
  const img = safeImage(a.assets?.large_image);
  const listening = a.type === 2 && ts?.start && ts?.end;
  const progress = listening ? Math.min(1, (now - ts!.start!) / (ts!.end! - ts!.start!)) : 0;
  return (
    <div className="activity-card">
      <h3>{t(`common.activity.heading_${activityVerbKey(a.type)}`)}</h3>
      <div className="activity-body">
        {img ? (
          <img className="activity-image" src={img} alt={a.assets?.large_text ?? ""} width={60} height={60} />
        ) : (
          <span className="activity-image placeholder" aria-hidden="true">
            <ActivityIcon type={a.type} />
          </span>
        )}
        <div className="activity-text">
          <strong className="truncate">{a.type === 2 && a.details ? a.details : a.name}</strong>
          {a.type !== 2 && a.details && <span className="truncate">{a.details}</span>}
          {a.state && <span className="truncate">{a.type === 2 ? t("common.activity.by", { artist: a.state }) : a.state}</span>}
          {a.party?.size && <span>{t("common.activity.party", { current: a.party.size[0], max: a.party.size[1] })}</span>}
          {ts?.start && !listening && <span className="muted">{t("common.activity.elapsed", { time: elapsed(now - ts.start) })}</span>}
          {ts?.end && !ts.start && <span className="muted">{t("common.activity.left", { time: elapsed(ts.end - now) })}</span>}
        </div>
      </div>
      {listening && (
        <div className="activity-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress * 100)} aria-label={t("common.activity.progress")}>
          <span style={{ width: `${progress * 100}%` }} />
          <small>
            {elapsed(now - ts!.start!)} / {elapsed(ts!.end! - ts!.start!)}
          </small>
        </div>
      )}
      {(a.buttons?.length || (a.url && (a.type === 1 || a.type === 2))) && (
        <div className="activity-buttons">
          {a.url && (a.type === 1 || a.type === 2) && (
            <button className="secondary" onClick={() => openExternal(a.url!)}>
              {a.type === 1 ? t("common.activity.watch") : t("common.activity.open", { name: a.name })}
            </button>
          )}
          {a.buttons?.map((b) => (
            <button key={b.label} className="secondary" onClick={() => openExternal(b.url)}>
              {b.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

const CONNECTION_NAMES: Record<string, string> = {
  github: "GitHub",
  twitch: "Twitch",
  spotify: "Spotify",
  reddit: "Reddit",
  youtube: "YouTube",
  steam: "Steam",
};

function ConnectionBadge({ type }: { type: string }) {
  return (
    <span className={`connection-badge connection-${type}`} aria-hidden="true">
      {(CONNECTION_NAMES[type] ?? type).slice(0, 1)}
    </span>
  );
}

/** Activities and connected accounts on a profile. */
export function ProfileExtras({ userId, activities, connections }: { userId: string; activities?: Activity[]; connections?: Connection[] }) {
  const { t } = useT();
  const list = useActivities(userId, activities);
  return (
    <>
      {list.map((a, i) => (
        <section key={`${a.name}-${i}`}>
          <ActivityCard a={a} />
        </section>
      ))}
      {connections && connections.length > 0 && (
        <section>
          <h3>{t("common.connections.on_profile")}</h3>
          <ul className="profile-connections">
            {connections.map((c) => (
              <li key={`${c.type}-${c.id}`}>
                <button className="connection-chip" onClick={() => c.url && openExternal(c.url)} disabled={!c.url} title={CONNECTION_NAMES[c.type] ?? c.type}>
                  <ConnectionBadge type={c.type} />
                  <span className="truncate">{c.name}</span>
                  <span className="sr-only">({CONNECTION_NAMES[c.type] ?? c.type})</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

/* ---------- Settings > Connections ---------- */

export function ConnectionsSection() {
  const { t } = useT();
  const [providers, setProviders] = useState<{ type: string; name: string }[] | null>(null);
  const [mine, setMine] = useState<Connection[]>([]);
  const [error, setError] = useState("");

  const load = () => {
    api<Connection[]>("GET", "/users/@me/connections").then(setMine).catch(() => {});
  };
  useEffect(() => {
    api<{ type: string; name: string }[]>("GET", "/connections").then(setProviders).catch(() => setProviders([]));
    load();
    // The window the service sent back to tells us when it's done.
    const msg = (e: MessageEvent) => {
      if (e.origin === location.origin && e.data?.type === "phoenix-connection") load();
    };
    window.addEventListener("message", msg);
    const focus = () => load();
    window.addEventListener("focus", focus);
    return () => {
      window.removeEventListener("message", msg);
      window.removeEventListener("focus", focus);
    };
  }, []);

  const connect = async (type: string) => {
    setError("");
    try {
      const { url } = await api<{ url: string }>("POST", `/users/@me/connections/${type}/authorize`);
      if (isNative()) openExternal(url);
      else if (!window.open(url, "phoenix-connect", "width=520,height=720")) location.href = url;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const patch = (c: Connection, body: Partial<Connection>) =>
    api<Connection[]>("PATCH", `/users/@me/connections/${c.connection_id}`, body).then(setMine).catch(() => {});
  const remove = (c: Connection) => api<Connection[]>("DELETE", `/users/@me/connections/${c.connection_id}`).then(setMine).catch(() => {});

  return (
    <div className="stack">
      <p className="muted">{t("common.connections.intro")}</p>
      {providers && providers.length === 0 && <p className="muted">{t("common.connections.none_available")}</p>}
      {providers && providers.length > 0 && (
        <ul className="connection-picker" aria-label={t("common.connections.add")}>
          {providers.map((p) => (
            <li key={p.type}>
              <button className="connection-add" onClick={() => connect(p.type)} aria-label={t("common.connections.connect", { name: p.name })}>
                <ConnectionBadge type={p.type} />
                <span>{p.name}</span>
                <Plus aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {mine.map((c) => (
        <section key={c.connection_id} className="settings-group-box connection-row">
          <header>
            <ConnectionBadge type={c.type} />
            <div>
              <strong>{c.name}</strong>
              <div className="muted small">{CONNECTION_NAMES[c.type] ?? c.type}</div>
            </div>
            <button className="icon-button danger" onClick={() => remove(c)} aria-label={t("common.connections.remove", { name: c.name })} title={t("common.connections.remove", { name: c.name })}>
              <Unplug />
            </button>
          </header>
          <label className="switch-row">
            <span className="switch-label">{t("common.connections.show_on_profile")}</span>
            <input type="checkbox" role="switch" className="switch" checked={c.visibility === 1} onChange={(e) => patch(c, { visibility: e.target.checked ? 1 : 0 })} />
          </label>
          {c.type === "spotify" && (
            <label className="switch-row">
              <span className="switch-label">{t("common.connections.show_spotify")}</span>
              <input type="checkbox" role="switch" className="switch" checked={!!c.show_activity} onChange={(e) => patch(c, { show_activity: e.target.checked })} />
            </label>
          )}
        </section>
      ))}
    </div>
  );
}

/* ---------- Settings > Activity and games ---------- */

export function ActivitySection() {
  const { t } = useT();
  const { state, send, dispatch } = useApp();
  const [share, setShare] = useState(shareActivity);
  const [info, setInfo] = useState<NativeInfo | null>(null);
  const [games, setGames] = useState<RegisteredGame[]>([]);
  const [running, setRunning] = useState<{ exe: string; name: string | null }[]>([]);
  const [pick, setPick] = useState("");
  const mine = state.me ? state.activities[state.me.id] ?? [] : [];

  useEffect(() => {
    nativeInfo().then(setInfo);
    if (!isNative()) return;
    invokeNative<RegisteredGame[]>("get_registered_games").then(setGames).catch(() => {});
    invokeNative<{ exe: string; name: string | null }[]>("running_games").then(setRunning).catch(() => {});
    return onNative((e) => e.type === "running_games" && setRunning(e.games));
  }, []);

  const saveGames = (list: RegisteredGame[]) => {
    setGames(list);
    invokeNative("set_registered_games", { games: list }).catch(() => {});
  };
  const toggleShare = (v: boolean) => {
    setShare(v);
    localStorage.setItem(SHARE_KEY, v ? "1" : "0");
    if (!v) {
      send("presence_update", { activities: [] });
      dispatch({ type: "dispatch", t: "MY_ACTIVITIES", d: [] });
    } else {
      invokeNative("rescan_games").catch(() => {});
    }
  };
  const unregistered = useMemo(() => running.filter((r) => !games.some((g) => g.exe.toLowerCase() === r.exe.toLowerCase())), [running, games]);

  return (
    <div className="stack">
      <section className="settings-group-box">
        <label className="switch-row">
          <span>
            <span className="switch-label">{t("common.activity.share")}</span>
            <span className="switch-hint">{t("common.activity.share_hint")}</span>
          </span>
          <input type="checkbox" role="switch" className="switch" checked={share} onChange={(e) => toggleShare(e.target.checked)} />
        </label>
      </section>

      <section className="settings-group-box">
        <h2>{t("common.activity.now")}</h2>
        {mine.length === 0 ? <p className="muted">{t("common.activity.nothing")}</p> : mine.map((a, i) => <ActivityCard key={i} a={a} />)}
      </section>

      {!info?.desktop ? (
        <section className="settings-group-box">
          <h2>{t("common.activity.games")}</h2>
          <p className="muted">{t("common.activity.get_app")}</p>
        </section>
      ) : (
        <>
          <section className="settings-group-box">
            <h2>{t("common.activity.games")}</h2>
            <p className="muted">{t("common.activity.games_hint")}</p>
            {unregistered.length > 0 && (
              <div className="row">
                <label className="sr-only" htmlFor="add-game">
                  {t("common.activity.add_game")}
                </label>
                <select id="add-game" value={pick} onChange={(e) => setPick(e.target.value)}>
                  <option value="">{t("common.activity.pick_running")}</option>
                  {unregistered.map((r) => (
                    <option key={r.exe} value={r.exe}>
                      {r.name ?? r.exe}
                    </option>
                  ))}
                </select>
                <button
                  disabled={!pick}
                  onClick={() => {
                    const r = running.find((x) => x.exe === pick);
                    if (r) saveGames([...games, { exe: r.exe, name: r.name ?? r.exe.replace(/\.(exe|app)$/i, ""), enabled: true }]);
                    setPick("");
                  }}
                >
                  <Plus aria-hidden="true" /> {t("common.activity.add_game")}
                </button>
              </div>
            )}
            <ul className="game-list">
              {games.length === 0 && <li className="muted">{t("common.activity.no_games")}</li>}
              {games.map((g, i) => (
                <li key={g.exe}>
                  <Gamepad2 aria-hidden="true" />
                  <input
                    aria-label={t("common.activity.game_name", { exe: g.exe })}
                    value={g.name}
                    maxLength={128}
                    onChange={(e) => saveGames(games.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))}
                  />
                  <small className="muted truncate">{g.exe}</small>
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch"
                    aria-label={t("common.activity.game_show", { name: g.name })}
                    checked={g.enabled}
                    onChange={(e) => saveGames(games.map((x, j) => (j === i ? { ...x, enabled: e.target.checked } : x)))}
                  />
                  <button className="icon-button danger" onClick={() => saveGames(games.filter((_, j) => j !== i))} aria-label={t("common.activity.game_remove", { name: g.name })}>
                    <Trash2 />
                  </button>
                </li>
              ))}
            </ul>
          </section>
          {info.overlay && (
            <section className="settings-group-box">
              <h2>
                <Layers aria-hidden="true" className="inline-icon" /> {t("common.overlay.title")}
              </h2>
              <p className="muted">{t("common.overlay.hint", { hotkey: info.overlay_hotkey })}</p>
              <button className="secondary" onClick={() => invokeNative("toggle_overlay").catch(() => {})}>
                {t("common.overlay.toggle")}
              </button>
            </section>
          )}
          {info.rpc && (
            <section className="settings-group-box">
              <h2>
                <Link2 aria-hidden="true" className="inline-icon" /> {t("common.activity.rpc_title")}
              </h2>
              <p className="muted">{t("common.activity.rpc_hint")}</p>
            </section>
          )}
        </>
      )}
    </div>
  );
}

/**
 * Connects the page to the Phoenix app when it runs inside one: shares detected games as your
 * activity, keeps the app icon's unread badge current, and hands deep links to the router.
 * Renders nothing.
 */
export function NativeBridge() {
  const { state, send, dispatch, connection } = useApp();

  // Tell the app which games to look for (this server's list).
  useEffect(() => {
    if (!isNative()) return;
    api<unknown[]>("GET", "/applications/detectable")
      .then((list) => invokeNative("set_detectable", { list }))
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!isNative()) return;
    return onNative((e) => {
      if (e.type === "activities") {
        const list = shareActivity() ? e.activities : [];
        send("presence_update", { activities: list });
        dispatch({ type: "dispatch", t: "MY_ACTIVITIES", d: list });
      } else if (e.type === "deep_link") {
        try {
          const u = new URL(e.url);
          const path = u.pathname.replace(/^\/+/, "/");
          if (u.host === "invite" || path.startsWith("/invite/")) location.href = `/invite/${path.split("/").filter(Boolean).pop()}`;
        } catch {}
      }
    });
  }, [send, dispatch]);

  // After a reconnect, ask the app to send what's running again.
  useEffect(() => {
    if (isNative() && connection === "ready") invokeNative("rescan_games").catch(() => {});
  }, [connection]);

  useOverlayFeed();

  const mentions = useMemo(() => Object.values(state.readStates).reduce((n, r) => n + (r.mention_count ?? 0), 0), [state.readStates]);
  useEffect(() => setBadge(mentions), [mentions]);
  return null;
}

/** What the overlay window shows, sent through the app from this (main) window. */
export interface OverlayState {
  channel: string | null;
  members: { id: string; name: string; avatar: string | null; speaking: boolean; muted: boolean }[];
  muted: boolean;
  deafened: boolean;
  messages: { id: string; author: string; avatar: string | null; where: string; text: string }[];
}

/** Keeps the overlay window up to date and carries out what's clicked there. */
function useOverlayFeed() {
  const { state } = useApp();
  const voice = useVoice();
  const [messages, setMessages] = useState<OverlayState["messages"]>([]);
  const actions = useMemo(() => ({ mute: voice.toggleMute, deafen: voice.toggleDeafen }), [voice.toggleMute, voice.toggleDeafen]);

  // DMs and mentions, newest first.
  useEffect(() => {
    if (!isNative()) return;
    const on = (e: Event) => {
      const { t, d } = (e as CustomEvent<{ t: string; d: any }>).detail;
      const me = state.me;
      if (t !== "MESSAGE_CREATE" || !me || d.author?.id === me.id || d.type !== 0) return;
      const dm = state.dms[d.channel_id];
      const mentioned = typeof d.content === "string" && (d.content.includes(`<@${me.id}>`) || d.mention_everyone);
      if (!dm && !mentioned) return;
      const server = d.guild_id ? state.servers[d.guild_id] : Object.values(state.servers).find((s) => s.channels.some((c) => c.id === d.channel_id));
      const ch = server?.channels.find((c) => c.id === d.channel_id);
      setMessages((list) =>
        [{ id: d.id, author: displayName(d.author), avatar: d.author?.avatar_url ?? null, where: dm ? "" : `#${ch?.name ?? ""}`, text: String(d.content).slice(0, 140) }, ...list].slice(0, 5),
      );
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [state.me, state.dms, state.servers]);

  const members = useMemo(() => {
    if (!voice.channelId) return [];
    return Object.values(state.voice)
      .filter((v) => v.channel_id === voice.channelId)
      .map((v) => {
        const u =
          v.user_id === state.me?.id
            ? state.me
            : Object.values(state.members)
                .flat()
                .find((m) => m.user.id === v.user_id)?.user ?? Object.values(state.relationships).find((r) => r.id === v.user_id)?.user;
        return { id: v.user_id, name: u ? displayName(u) : v.user_id, avatar: u?.avatar_url ?? null, speaking: voice.speaking.has(v.user_id), muted: !!(v.self_mute || v.self_deaf) };
      });
  }, [voice.channelId, voice.speaking, state.voice, state.members, state.relationships, state.me]);

  const channelName = useMemo(() => {
    if (!voice.channelId) return null;
    for (const s of Object.values(state.servers)) {
      const c = s.channels.find((x) => x.id === voice.channelId);
      if (c) return c.name;
    }
    return null;
  }, [voice.channelId, state.servers]);

  useEffect(() => {
    if (!isNative()) return;
    const overlay: OverlayState = { channel: channelName, members, muted: voice.muted, deafened: voice.deafened, messages };
    invokeNative("overlay_push", { state: overlay }).catch(() => {});
  }, [channelName, members, voice.muted, voice.deafened, messages]);

  useEffect(() => {
    if (!isNative()) return;
    const on = (e: Event) => {
      const a = (e as CustomEvent<{ type: string; action?: string }>).detail;
      if (a?.type === "overlay_action" && (a.action === "mute" || a.action === "deafen")) actions[a.action]();
    };
    window.addEventListener("phoenix-native", on);
    return () => window.removeEventListener("phoenix-native", on);
  }, [actions]);
}
