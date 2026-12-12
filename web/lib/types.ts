export type Id = string;

export interface Badge {
  id: string;
  tier: string | null;
  granted_at: string;
}

export interface User {
  id: Id;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  banner_url: string | null;
  bio: string | null;
  pronouns: string | null;
  status_text: string | null;
  staff_rank: string | null;
  created_at: string;
  badges: Badge[];
}

export interface Me extends User {
  email: string;
  mfa_enabled: boolean;
}

export const ChannelType = { TEXT: 0, DM: 1, VOICE: 2, GROUP_DM: 3, CATEGORY: 4, ANNOUNCEMENT: 5, STAGE: 13 } as const;

export interface Channel {
  id: Id;
  server_id: Id | null;
  type: number;
  name: string | null;
  topic: string | null;
  parent_id: Id | null;
  position: number;
  slowmode_seconds: number;
  owner_id: Id | null;
  last_message_id: Id | null;
  recipients?: User[];
}

export interface Role {
  id: Id;
  server_id: Id;
  name: string;
  color: number;
  position: number;
  permissions: string;
  hoist: boolean;
  mentionable: boolean;
}

export interface Member {
  user: User;
  server_id: Id;
  nickname: string | null;
  roles: Id[];
  joined_at: string;
  communication_disabled_until?: string | null;
  status?: string;
}

export interface Server {
  id: Id;
  name: string;
  icon_url: string | null;
  description: string | null;
  owner_id: Id;
  created_at: string;
  channels: Channel[];
  roles: Role[];
  member: Member | null;
  permissions: string;
  verification_level?: number;
  mfa_level?: number;
  raid_protection?: boolean;
  alert_channel_id?: Id | null;
  joins_paused_until?: string | null;
}

export interface Reaction {
  emoji: string;
  count: number;
  me: boolean;
}

export interface Attachment {
  id: Id;
  filename: string;
  content_type: string;
  size: number;
  width: number | null;
  height: number | null;
  description: string | null;
  url: string;
}

export interface Embed {
  type: "link" | "image" | "automod";
  url: string;
  title?: string;
  description?: string;
  site_name?: string;
  color?: string;
  image?: string;
}

export const MessageType = { DEFAULT: 0, AUTOMOD_ALERT: 24 } as const;

export interface Message {
  id: Id;
  channel_id: Id;
  server_id?: Id;
  type?: number;
  content: string;
  reply_to_id: Id | null;
  edited_at: string | null;
  created_at: string;
  author: User | null;
  reactions: Reaction[];
  attachments: Attachment[];
  embeds: Embed[];
  nonce?: string | null;
  pending?: boolean;
}

export interface Relationship {
  id: Id;
  type: 1 | 2 | 3 | 4;
  nickname: string | null;
  user: User;
}

export interface VoiceState {
  user_id: Id;
  channel_id: Id | null;
  server_id?: Id;
  left_channel_id?: Id;
  self_mute: boolean;
  self_deaf: boolean;
  self_video: boolean;
  self_stream: boolean;
  suppress?: boolean;
  request_to_speak_timestamp?: string | null;
}

export interface Ready {
  user: Me;
  servers: Server[];
  dms: Channel[];
  relationships: Relationship[];
  presences: { user_id: Id; status: string }[];
  voice_states: VoiceState[];
  voice_enabled: boolean;
  instance: { name: string; version: string };
}

export const Perm = {
  CONNECT: 1n << 20n,
  SPEAK: 1n << 21n,
  MUTE_MEMBERS: 1n << 22n,
  MOVE_MEMBERS: 1n << 24n,
  CREATE_INVITE: 1n << 0n,
  KICK_MEMBERS: 1n << 1n,
  BAN_MEMBERS: 1n << 2n,
  VIEW_AUDIT_LOG: 1n << 7n,
  MODERATE_MEMBERS: 1n << 40n,
  ADMINISTRATOR: 1n << 3n,
  MANAGE_CHANNELS: 1n << 4n,
  MANAGE_SERVER: 1n << 5n,
  ADD_REACTIONS: 1n << 6n,
  VIEW_CHANNEL: 1n << 10n,
  SEND_MESSAGES: 1n << 11n,
  MANAGE_MESSAGES: 1n << 13n,
  MANAGE_ROLES: 1n << 28n,
} as const;

export function has(perms: string | undefined, bit: bigint): boolean {
  if (!perms) return false;
  const p = BigInt(perms);
  return (p & Perm.ADMINISTRATOR) !== 0n || (p & bit) === bit;
}

export function displayName(u: User | null | undefined): string {
  return u?.display_name || u?.username || "Unknown";
}

/** An audit log entry from GET /servers/{id}/audit-log. */
export interface AuditEntry {
  id: Id;
  actor_id: Id | null;
  action: string;
  target_id: Id | null;
  reason: string | null;
  changes: Record<string, unknown> | null;
  created_at: string;
}

export interface AutoModRule {
  id: Id;
  server_id: Id;
  name: string;
  enabled: boolean;
  kind: "keyword" | "regex" | "mention_spam" | "links" | "spam";
  config: {
    keywords?: string[];
    allow?: string[];
    patterns?: string[];
    mention_limit?: number;
    block_all_links?: boolean;
    blocked_domains?: string[];
    allowed_domains?: string[];
    block_invites?: boolean;
    max_duplicates?: number;
    max_messages?: number;
    window_seconds?: number;
  };
  actions: { block: boolean; alert: boolean; timeout_seconds: number; message?: string };
  exempt_roles: Id[];
  exempt_channels: Id[];
}

export function timedOut(m: Member | null | undefined): boolean {
  return !!m?.communication_disabled_until && new Date(m.communication_disabled_until).getTime() > Date.now();
}
