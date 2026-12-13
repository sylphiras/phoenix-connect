import type { State } from "./store";
import type { Message, NotifyLevel } from "./types";

const DEFAULT_LEVEL: NotifyLevel = "mentions";

function overrides(state: State) {
  return state.me?.settings?.notification_overrides ?? {};
}

export function serverPrefs(state: State, serverId: string) {
  const o = overrides(state)[serverId] ?? {};
  return { level: o.level ?? DEFAULT_LEVEL, muted: !!o.muted, suppress_everyone: !!o.suppress_everyone };
}

/** What applies in a channel: its own choice, or its server's. */
export function channelPrefs(state: State, channelId: string, serverId: string | null | undefined) {
  const o = overrides(state)[channelId] ?? {};
  if (!serverId) return { level: (o.level ?? "all") as NotifyLevel, muted: !!o.muted, ownLevel: o.level ?? null, suppress_everyone: false };
  const s = serverPrefs(state, serverId);
  return { level: o.level ?? s.level, muted: !!o.muted || s.muted, ownLevel: o.level ?? null, suppress_everyone: s.suppress_everyone };
}

/** Whether a new message should notify me (sound or desktop), by my notification settings. */
export function shouldNotify(state: State, m: Message, mentioned: boolean): boolean {
  const serverId = m.server_id ?? null;
  const p = channelPrefs(state, m.channel_id, serverId);
  if (p.muted || p.level === "none") return false;
  if (!serverId) return true; // DMs
  if (p.level === "all") return true;
  if (!mentioned) return false;
  // @everyone and @here can be switched off per server.
  if (p.suppress_everyone && m.mention_everyone && !m.mentions?.includes(state.me?.id ?? "")) return false;
  return true;
}
