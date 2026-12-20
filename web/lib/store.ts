import { channelPrefs, serverPrefs } from "./notify";
import type { Activity } from "./native";
import type { Caption, Channel, Me, Member, Message, Ready, ReadState, Relationship, Role, ScheduledEvent, Server, User, VoiceState } from "./types";

export interface State {
  me: Me | null;
  servers: Record<string, Server>;
  serverOrder: string[];
  dms: Record<string, Channel>;
  relationships: Record<string, Relationship>;
  presences: Record<string, string>;
  /** What people are doing (rich presence), by user id. Mine too, when this device shares it. */
  activities: Record<string, Activity[]>;
  messages: Record<string, Message[]>;
  hasMore: Record<string, boolean>;
  members: Record<string, Member[]>;
  typing: Record<string, Record<string, { username: string; until: number }>>;
  instanceName: string;
  /** Who is in which call, by user id. */
  voice: Record<string, VoiceState>;
  voiceEnabled: boolean;
  transcription: { enabled: boolean; live_captions: boolean };
  /** Recent live captions per voice channel, newest last. */
  captions: Record<string, Caption[]>;
  /** Upcoming and live events by server, once loaded. */
  events: Record<string, ScheduledEvent[]>;
  /** The latest "starting soon" reminder, until dismissed. */
  reminder: ScheduledEvent | null;
  /** What I've read in each channel, and unread mentions there. */
  readStates: Record<string, ReadState>;
  /** Notes only I can see (spam cooldowns, being disconnected from an empty call). Not saved. */
  ephemeral: EphemeralNote[];
  /** Channels where automatic anti-spam slowmode is on, until ends_at. */
  autoSlowmode: Record<string, { seconds: number; ends_at: string }>;
}

export interface EphemeralNote {
  id: string;
  kind: string;
  content: string;
  created_at: string;
}

export const initialState: State = {
  me: null,
  servers: {},
  serverOrder: [],
  dms: {},
  relationships: {},
  presences: {},
  activities: {},
  messages: {},
  hasMore: {},
  members: {},
  typing: {},
  instanceName: "Phoenix Connect",
  voice: {},
  voiceEnabled: false,
  transcription: { enabled: false, live_captions: false },
  captions: {},
  events: {},
  reminder: null,
  readStates: {},
  ephemeral: [],
  autoSlowmode: {},
};

export type Action =
  | { type: "dispatch"; t: string; d: any }
  | { type: "history"; channelId: string; messages: Message[]; older: boolean; hasMore: boolean }
  | { type: "members"; serverId: string; members: Member[] }
  | { type: "events"; serverId: string; events: ScheduledEvent[] }
  | { type: "dismiss_reminder" }
  | { type: "optimistic"; message: Message }
  | { type: "failed"; channelId: string; nonce: string }
  | { type: "typing_expire" }
  | { type: "dismiss_ephemeral"; id: string }
  | { type: "me"; me: Me };

function upsertMessage(list: Message[] = [], m: Message): Message[] {
  const i = list.findIndex((x) => x.id === m.id || (m.nonce && x.nonce === m.nonce));
  if (i === -1) return [...list, m];
  const copy = [...list];
  copy[i] = { ...m, pending: false };
  return copy;
}

function patchServer(state: State, serverId: string | null | undefined, fn: (s: Server) => Server): State {
  if (!serverId || !state.servers[serverId]) return state;
  return { ...state, servers: { ...state.servers, [serverId]: fn(state.servers[serverId]) } };
}

function updateUserEverywhere(state: State, u: User): State {
  const fix = (m: Message) => (m.author?.id === u.id ? { ...m, author: { ...m.author, ...u } } : m);
  const messages: State["messages"] = {};
  for (const [k, v] of Object.entries(state.messages)) messages[k] = v.map(fix);
  const me = state.me?.id === u.id ? { ...state.me, ...u } : state.me;
  const members: State["members"] = {};
  for (const [k, v] of Object.entries(state.members)) members[k] = v.map((m) => (m.user.id === u.id ? { ...m, user: { ...m.user, ...u } } : m));
  const dms: State["dms"] = {};
  for (const [k, c] of Object.entries(state.dms))
    dms[k] = c.recipients?.some((r) => r.id === u.id) ? { ...c, recipients: c.recipients.map((r) => (r.id === u.id ? { ...r, ...u } : r)) } : c;
  return { ...state, messages, me, members, dms };
}

function onMessageCreate(state: State, m: Message): State {
    const typing = { ...state.typing };
    if (m.author && typing[m.channel_id]?.[m.author.id]) {
      typing[m.channel_id] = { ...typing[m.channel_id] };
      delete typing[m.channel_id][m.author.id];
    }
    const next: State = { ...state, typing };
    if (state.messages[m.channel_id]) {
      next.messages = { ...state.messages, [m.channel_id]: upsertMessage(state.messages[m.channel_id], m) };
    }
    // Bump the channel's last message (used for DM ordering).
    if (!m.server_id && state.dms[m.channel_id]) {
      next.dms = { ...state.dms, [m.channel_id]: { ...state.dms[m.channel_id], last_message_id: m.id } };
    }
    // A message in a thread: count it, and show it on the message the thread started from.
    const thread = m.server_id ? state.servers[m.server_id]?.threads?.find((x) => x.id === m.channel_id) : undefined;
    if (thread?.thread_metadata && m.server_id) {
      const meta = { ...thread.thread_metadata, message_count: thread.thread_metadata.message_count + 1, archived: false, last_activity_at: m.created_at };
      const mine = m.author?.id === state.me?.id;
      const patched = patchServer(next, m.server_id, (s) => ({
        ...s,
        threads: (s.threads ?? []).map((x) => (x.id === thread.id ? { ...x, thread_metadata: meta } : x)),
        joined_threads: mine && !(s.joined_threads ?? []).includes(thread.id) ? [...(s.joined_threads ?? []), thread.id] : s.joined_threads,
      }));
      const parentList = thread.parent_id ? patched.messages[thread.parent_id] : undefined;
      if (parentList && thread.parent_id) {
        patched.messages = {
          ...patched.messages,
          [thread.parent_id]: parentList.map((x) =>
            x.id === thread.id && x.thread ? { ...x, thread: { ...x.thread, message_count: x.thread.message_count + 1 } } : x,
          ),
        };
      }
      return patched;
    }
    return next;
}

export function maxId(a: string | undefined, b: string): string {
  if (!a) return b;
  return BigInt(a) > BigInt(b) ? a : b;
}

/** Whether a message pings me: a direct mention, one of my roles, or @everyone. */
export function mentionsMe(state: State, m: Message): boolean {
  const me = state.me;
  if (!me || m.author?.id === me.id) return false;
  if (m.mentions?.includes(me.id) || m.mention_everyone) return true;
  if (m.mention_roles?.length && m.server_id) {
    const mine = state.servers[m.server_id]?.member?.roles ?? [];
    return m.mention_roles.some((r) => mine.includes(r));
  }
  return false;
}

/** Keep each channel's latest message and my read state current, for unread markers and badges. */
function trackUnread(state: State, m: Message): State {
  if (m.pending || (m.type ?? 0) !== 0) return state;
  let next = state;
  if (m.server_id && state.servers[m.server_id]?.channels.some((c) => c.id === m.channel_id)) {
    next = patchServer(next, m.server_id, (s) => ({ ...s, channels: s.channels.map((c) => (c.id === m.channel_id ? { ...c, last_message_id: m.id } : c)) }));
  }
  const rs = next.readStates[m.channel_id];
  if (m.author?.id === state.me?.id) {
    return { ...next, readStates: { ...next.readStates, [m.channel_id]: { last_read_id: m.id, mention_count: 0 } } };
  }
  const dm = !m.server_id && !!state.dms[m.channel_id];
  if (dm || mentionsMe(state, m)) {
    return { ...next, readStates: { ...next.readStates, [m.channel_id]: { last_read_id: rs?.last_read_id ?? "0", mention_count: (rs?.mention_count ?? 0) + 1 } } };
  }
  return next;
}

export function reducer(state: State, action: Action): State {
  switch (action.type) {
    case "history": {
      const existing = state.messages[action.channelId] ?? [];
      const merged = action.older ? [...action.messages, ...existing] : action.messages;
      return {
        ...state,
        messages: { ...state.messages, [action.channelId]: merged },
        hasMore: { ...state.hasMore, [action.channelId]: action.hasMore },
      };
    }
    case "members":
      return { ...state, members: { ...state.members, [action.serverId]: action.members } };
    case "events":
      return { ...state, events: { ...state.events, [action.serverId]: sortEvents(action.events) } };
    case "dismiss_reminder":
      return { ...state, reminder: null };
    case "optimistic":
      return {
        ...state,
        messages: {
          ...state.messages,
          [action.message.channel_id]: [...(state.messages[action.message.channel_id] ?? []), action.message],
        },
      };
    case "failed":
      return {
        ...state,
        messages: {
          ...state.messages,
          [action.channelId]: (state.messages[action.channelId] ?? []).filter((m) => m.nonce !== action.nonce),
        },
      };
    case "dismiss_ephemeral":
      return { ...state, ephemeral: state.ephemeral.filter((n) => n.id !== action.id) };
    case "me":
      return { ...updateUserEverywhere(state, action.me), me: action.me };
    case "typing_expire": {
      const now = Date.now();
      let changed = false;
      const typing: State["typing"] = {};
      for (const [cid, users] of Object.entries(state.typing)) {
        const kept = Object.fromEntries(Object.entries(users).filter(([, v]) => v.until > now));
        if (Object.keys(kept).length !== Object.keys(users).length) changed = true;
        typing[cid] = kept;
      }
      return changed ? { ...state, typing } : state;
    }
    case "dispatch":
      return applyDispatch(state, action.t, action.d);
  }
}

function applyDispatch(state: State, t: string, d: any): State {
  switch (t) {
    case "READY": {
      const r = d as Ready;
      return {
        ...initialState,
        // Keep loaded history so a reconnect doesn't blank the screen.
        messages: state.messages,
        hasMore: state.hasMore,
        me: r.user,
        servers: Object.fromEntries(r.servers.map((s) => [s.id, s])),
        serverOrder: r.servers.map((s) => s.id),
        dms: Object.fromEntries(r.dms.map((c) => [c.id, c])),
        relationships: Object.fromEntries(r.relationships.map((x) => [x.id, x])),
        presences: Object.fromEntries(r.presences.map((p) => [p.user_id, p.status])),
        activities: {
          ...Object.fromEntries(r.presences.filter((p) => p.activities?.length).map((p) => [p.user_id, p.activities!])),
          ...(state.activities[r.user.id] ? { [r.user.id]: state.activities[r.user.id] } : {}),
        },
        instanceName: r.instance.name,
        voice: Object.fromEntries((r.voice_states ?? []).map((v) => [v.user_id, v])),
        voiceEnabled: !!r.voice_enabled,
        transcription: r.transcription ?? { enabled: false, live_captions: false },
        readStates: Object.fromEntries((r.read_states ?? []).map((x) => [x.channel_id, { last_read_id: x.last_read_id, mention_count: x.mention_count }])),
      };
    }
    case "SERVER_CREATE": {
      const s = d as Server;
      return {
        ...state,
        servers: { ...state.servers, [s.id]: s },
        serverOrder: state.serverOrder.includes(s.id) ? state.serverOrder : [...state.serverOrder, s.id],
      };
    }
    case "SERVER_UPDATE":
      return patchServer(state, d.id, (s) => ({ ...s, ...d }));
    case "SERVER_DELETE": {
      const servers = { ...state.servers };
      delete servers[d.id];
      return { ...state, servers, serverOrder: state.serverOrder.filter((x) => x !== d.id) };
    }
    case "CHANNEL_CREATE":
    case "CHANNEL_UPDATE": {
      const c = d as Channel;
      if (!c.server_id) return { ...state, dms: { ...state.dms, [c.id]: c } };
      return patchServer(state, c.server_id, (s) => {
        const others = s.channels.filter((x) => x.id !== c.id);
        return { ...s, channels: [...others, c].sort((a, b) => a.position - b.position || (a.id < b.id ? -1 : 1)) };
      });
    }
    case "CHANNEL_DELETE": {
      if (!d.server_id) {
        const dms = { ...state.dms };
        delete dms[d.id];
        return { ...state, dms };
      }
      return patchServer(state, d.server_id, (s) => ({ ...s, channels: s.channels.filter((c) => c.id !== d.id) }));
    }
    case "THREAD_CREATE":
    case "THREAD_UPDATE": {
      const c = d as Channel;
      return patchServer(state, c.server_id, (s) => ({
        ...s,
        threads: [c, ...(s.threads ?? []).filter((x) => x.id !== c.id)],
        joined_threads:
          t === "THREAD_CREATE" && c.owner_id === state.me?.id && !(s.joined_threads ?? []).includes(c.id)
            ? [...(s.joined_threads ?? []), c.id]
            : s.joined_threads,
      }));
    }
    case "THREAD_MEMBERS_UPDATE": {
      const { id, server_id, joined } = d as { id: string; server_id: string; joined: boolean };
      return patchServer(state, server_id, (s) => {
        const cur = (s.joined_threads ?? []).filter((x) => x !== id);
        return { ...s, joined_threads: joined ? [...cur, id] : cur };
      });
    }
    case "THREAD_DELETE":
      return patchServer(state, d.server_id, (s) => ({
        ...s,
        threads: (s.threads ?? []).filter((x) => x.id !== d.id),
        joined_threads: (s.joined_threads ?? []).filter((x) => x !== d.id),
      }));
    case "ROLE_CREATE":
    case "ROLE_UPDATE": {
      const r = d as Role;
      return patchServer(state, r.server_id, (s) => ({
        ...s,
        roles: [...s.roles.filter((x) => x.id !== r.id), r].sort((a, b) => a.position - b.position),
      }));
    }
    case "ROLE_DELETE":
      return patchServer(state, d.server_id, (s) => ({ ...s, roles: s.roles.filter((r) => r.id !== d.role_id) }));
    case "MEMBER_ADD":
    case "MEMBER_UPDATE": {
      const m = d as Member;
      let next = state;
      if (state.members[m.server_id]) {
        const list = state.members[m.server_id].filter((x) => x.user.id !== m.user.id);
        next = { ...next, members: { ...next.members, [m.server_id]: [...list, m] } };
      }
      if (m.user.id === state.me?.id) next = patchServer(next, m.server_id, (s) => ({ ...s, member: m }));
      return next;
    }
    case "MEMBER_REMOVE": {
      const sid = d.server_id as string;
      if (!state.members[sid]) return state;
      return {
        ...state,
        members: { ...state.members, [sid]: state.members[sid].filter((m) => m.user.id !== d.user.id) },
      };
    }
    case "EPHEMERAL_MESSAGE":
      return { ...state, ephemeral: [...state.ephemeral.slice(-4), d as EphemeralNote] };
    case "CHANNEL_AUTO_SLOWMODE":
      return { ...state, autoSlowmode: { ...state.autoSlowmode, [d.channel_id]: { seconds: d.seconds, ends_at: d.ends_at } } };
    case "MESSAGE_CREATE":
      return trackUnread(onMessageCreate(state, d as Message), d as Message);
    case "MESSAGE_ACK":
      return {
        ...state,
        readStates: { ...state.readStates, [d.channel_id]: { last_read_id: maxId(state.readStates[d.channel_id]?.last_read_id, d.message_id), mention_count: 0 } },
      };
    case "MESSAGE_UPDATE": {
      const m = d as Message;
      const list = state.messages[m.channel_id];
      if (!list) return state;
      return {
        ...state,
        messages: { ...state.messages, [m.channel_id]: list.map((x) => (x.id === m.id ? { ...x, ...m, reactions: x.reactions, poll: x.poll ?? m.poll } : x)) },
      };
    }
    case "MESSAGE_DELETE_BULK": {
      const list = state.messages[d.channel_id];
      if (!list) return state;
      const gone = new Set<string>(d.ids);
      return { ...state, messages: { ...state.messages, [d.channel_id]: list.filter((x) => !gone.has(x.id)) } };
    }
    case "MESSAGE_DELETE": {
      const list = state.messages[d.channel_id];
      if (!list) return state;
      return { ...state, messages: { ...state.messages, [d.channel_id]: list.filter((x) => x.id !== d.id) } };
    }
    case "SERVER_EMOJIS_UPDATE":
      return patchServer(state, d.server_id, (s) => ({ ...s, emojis: d.emojis }));
    case "SERVER_STICKERS_UPDATE":
      return patchServer(state, d.server_id, (s) => ({ ...s, stickers: d.stickers }));
    case "SOUNDBOARD_SOUNDS_UPDATE":
      return patchServer(state, d.server_id, (s) => ({ ...s, soundboard_sounds: d.sounds }));
    case "MESSAGE_POLL_VOTE":
    case "MESSAGE_POLL_END": {
      const list = state.messages[d.channel_id];
      if (!list) return state;
      const mine = d.user_id === state.me?.id;
      return {
        ...state,
        messages: {
          ...state.messages,
          [d.channel_id]: list.map((m) => {
            if (m.id !== d.message_id || !m.poll) return m;
            if (t === "MESSAGE_POLL_END") return { ...m, poll: { ...m.poll, expires_at: d.expires_at } };
            const counts = d.counts as { id: number; count: number }[];
            const answers = m.poll.answers.map((a) => ({
              ...a,
              count: counts.find((c) => c.id === a.id)?.count ?? 0,
              me: mine ? (d.answer_ids as number[]).includes(a.id) : a.me,
            }));
            return { ...m, poll: { ...m.poll, answers, total: d.total } };
          }),
        },
      };
    }
    case "REACTION_ADD":
    case "REACTION_REMOVE": {
      const list = state.messages[d.channel_id];
      if (!list) return state;
      const mine = d.user_id === state.me?.id;
      const add = t === "REACTION_ADD";
      return {
        ...state,
        messages: {
          ...state.messages,
          [d.channel_id]: list.map((m) => {
            if (m.id !== d.message_id) return m;
            const existing = m.reactions.find((r) => r.emoji === d.emoji);
            let reactions = m.reactions;
            if (existing) {
              reactions = m.reactions
                .map((r) =>
                  r.emoji === d.emoji ? { ...r, count: r.count + (add ? 1 : -1), me: mine ? add : r.me } : r,
                )
                .filter((r) => r.count > 0);
            } else if (add) {
              reactions = [...m.reactions, { emoji: d.emoji, count: 1, me: mine }];
            }
            return { ...m, reactions };
          }),
        },
      };
    }
    case "TYPING_START": {
      if (d.user_id === state.me?.id) return state;
      return {
        ...state,
        typing: {
          ...state.typing,
          [d.channel_id]: { ...state.typing[d.channel_id], [d.user_id]: { username: d.username, until: Date.now() + 10_000 } },
        },
      };
    }
    case "VOICE_CAPTION": {
      const c = d as Caption;
      const list = [...(state.captions[c.channel_id] ?? []), c].slice(-30);
      return { ...state, captions: { ...state.captions, [c.channel_id]: list } };
    }
    case "VOICE_STATE_UPDATE": {
      const v = d as VoiceState;
      const voice = { ...state.voice };
      if (v.channel_id) voice[v.user_id] = v;
      else delete voice[v.user_id];
      return { ...state, voice };
    }
    case "PRESENCE_UPDATE":
      return {
        ...state,
        presences: { ...state.presences, [d.user_id]: d.status },
        activities: { ...state.activities, [d.user_id]: (d.activities as Activity[] | undefined) ?? [] },
      };
    case "MY_ACTIVITIES":
      return state.me ? { ...state, activities: { ...state.activities, [state.me.id]: d as Activity[] } } : state;
    case "USER_UPDATE":
      return updateUserEverywhere(state, d as User);
    case "USER_SETTINGS_UPDATE":
      return state.me ? { ...state, me: { ...state.me, settings: d } } : state;
    case "RELATIONSHIP_ADD":
      return { ...state, relationships: { ...state.relationships, [d.id]: d } };
    case "SCHEDULED_EVENT_CREATE":
    case "SCHEDULED_EVENT_UPDATE": {
      const e = d as ScheduledEvent;
      const list = state.events[e.server_id];
      if (!list) return state;
      const old = list.find((x) => x.id === e.id);
      const others = list.filter((x) => x.id !== e.id);
      const live = e.status === 1 || e.status === 2;
      // The creator is counted as interested when they create it.
      const me = old ? old.me : e.creator_id === state.me?.id;
      return { ...state, events: { ...state.events, [e.server_id]: sortEvents(live ? [...others, { ...e, me }] : others) } };
    }
    case "SCHEDULED_EVENT_DELETE": {
      const list = state.events[d.server_id];
      if (!list) return state;
      return { ...state, events: { ...state.events, [d.server_id]: list.filter((x) => x.id !== d.id) } };
    }
    case "SCHEDULED_EVENT_USER_ADD":
    case "SCHEDULED_EVENT_USER_REMOVE": {
      const list = state.events[d.server_id];
      if (!list) return state;
      const add = t === "SCHEDULED_EVENT_USER_ADD";
      const mine = d.user_id === state.me?.id;
      return {
        ...state,
        events: {
          ...state.events,
          [d.server_id]: list.map((x) =>
            x.id === d.event_id ? { ...x, user_count: Math.max(0, x.user_count + (add ? 1 : -1)), me: mine ? add : x.me } : x,
          ),
        },
      };
    }
    case "SCHEDULED_EVENT_REMINDER":
      return { ...state, reminder: d as ScheduledEvent };
    case "RELATIONSHIP_REMOVE": {
      const relationships = { ...state.relationships };
      delete relationships[d.id];
      return { ...state, relationships };
    }
    default:
      return state;
  }
}

/** Live events first, then soonest. */
function sortEvents(list: ScheduledEvent[]): ScheduledEvent[] {
  return [...list].sort((a, b) => b.status - a.status || a.start_at.localeCompare(b.start_at));
}

/** True when a channel has messages newer than what I've read. */
export function isUnread(state: State, c: Channel): boolean {
  if (!c.last_message_id) return false;
  const rs = state.readStates[c.id];
  if (!rs) return true;
  return BigInt(c.last_message_id) > BigInt(rs.last_read_id);
}

export function mentionCount(state: State, channelId: string): number {
  return state.readStates[channelId]?.mention_count ?? 0;
}

/** Unread and mention totals for a server, counting only channels I can see. */
export function serverUnread(state: State, s: Server): { unread: boolean; mentions: number } {
  let unread = false;
  let mentions = 0;
  const server = serverPrefs(state, s.id);
  for (const c of s.channels) {
    if (c.type === 2 || c.type === 4 || c.type === 13) continue;
    const p = channelPrefs(state, c.id, s.id);
    if (!p.muted && isUnread(state, c)) unread = true;
    if (p.level !== "none") mentions += mentionCount(state, c.id);
  }
  return { unread: unread && !server.muted, mentions };
}
