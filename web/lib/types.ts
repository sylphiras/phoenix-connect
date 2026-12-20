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
  accent_color?: number | null;
  /** Webhooks and apps, not a person. */
  bot?: boolean;
  /** Profile theme colors (0xRRGGBB). */
  theme_primary?: number | null;
  theme_accent?: number | null;
  /** Phoenix Plus is active. */
  plus?: boolean;
  /** Phoenix Shop items being worn. */
  cosmetics?: Cosmetics | null;
}

export interface Cosmetic {
  id: Id;
  style: string;
  asset_url: string | null;
}

export interface Cosmetics {
  avatar_decoration?: Cosmetic;
  profile_effect?: Cosmetic;
  nameplate?: Cosmetic;
}

export interface Me extends User {
  email: string;
  mfa_enabled: boolean;
  settings: UserSettings;
}

/** Settings synced across your devices. Every key is optional; see lib/settings.ts for defaults. */
export interface UserSettings {
  theme?: string;
  locale?: string;
  compact?: boolean;
  font_size?: number;
  time_24h?: boolean;
  reduced_motion?: boolean;
  autoplay_gifs?: boolean;
  show_embeds?: boolean;
  show_reactions?: boolean;
  reveal_spoilers?: boolean;
  /** Hides personal info (email, invite links) and quiets notifications while streaming. */
  streamer_mode?: boolean;
  /** Adds "Copy ID" to messages, users, channels and servers. */
  developer_mode?: boolean;
  dm_from_server_members?: boolean;
  friend_requests?: { everyone?: boolean; mutual_friends?: boolean; mutual_servers?: boolean };
  notifications?: { desktop?: boolean; sounds?: boolean; mentions_only?: boolean };
  /** Per-server and per-channel notification choices, keyed by server or channel id. */
  notification_overrides?: Record<string, NotifyOverride>;
  /** Server rail order and folders. A folder with id null is a server on its own. */
  server_folders?: ServerFolder[];
  /** Soundboard volume (0 to 1) and the sound that plays when you join voice. */
  soundboard?: { volume?: number; entrance?: { sound_id: Id; name: string; emoji?: string | null } | null };
  voice?: { input_device?: string; output_device?: string; noise_suppression?: boolean; echo_cancellation?: boolean; auto_gain?: boolean };
}

export type NotifyLevel = "all" | "mentions" | "none";
export interface NotifyOverride {
  /** Unset on a channel means "use the server's setting". */
  level?: NotifyLevel | null;
  muted?: boolean;
  suppress_everyone?: boolean;
}

export interface ServerFolder {
  id: string | null;
  name?: string | null;
  color?: number | null;
  server_ids: Id[];
}

export interface Session {
  id: string;
  user_agent: string | null;
  created_at: string;
  last_used_at: string;
  current: boolean;
}

export interface Profile {
  user: User;
  mutual_servers: { id: Id; name: string; icon_url: string | null }[];
  mutual_friends: User[];
  note: string | null;
  relationship: number | null;
  member: Member | null;
  status: string;
  is_friend: boolean;
  activities?: import("./native").Activity[];
  connections?: import("./native").Connection[];
}

export const ChannelType = { TEXT: 0, DM: 1, VOICE: 2, GROUP_DM: 3, CATEGORY: 4, ANNOUNCEMENT: 5, THREAD_PUBLIC: 11, THREAD_PRIVATE: 12, STAGE: 13, FORUM: 15, MEDIA: 16 } as const;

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
  permission_overwrites?: { id: Id; type: number; allow: string; deny: string }[];
  recipients?: User[];
  available_tags?: ForumTag[];
  default_sort?: number;
  thread_metadata?: ThreadMeta;
}

export interface ForumTag {
  id: Id;
  name: string;
  emoji?: string | null;
  moderated: boolean;
}

export interface ThreadMeta {
  archived: boolean;
  locked: boolean;
  auto_archive_minutes: number;
  message_count: number;
  applied_tags: Id[];
  last_activity_at: string;
  created_at: string;
}

export const isThread = (c: { type: number } | null | undefined) => c?.type === 11 || c?.type === 12;
export const hasPosts = (c: { type: number } | null | undefined) => c?.type === 15 || c?.type === 16;

/** A thread or post as listed by GET /channels/{id}/threads. */
export interface ThreadListing extends Channel {
  first_message: Message | null;
  owner: User | null;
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
  /** True until they accept the server's rules. */
  pending?: boolean;
  rules_accepted?: boolean;
  onboarded?: boolean;
  /** Per-server profile: shown instead of the main profile in this server. */
  avatar_url?: string | null;
  banner_url?: string | null;
  bio?: string | null;
  pronouns?: string | null;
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
  emojis?: CustomEmoji[];
  stickers?: Sticker[];
  soundboard_sounds?: SoundboardSound[];
  member: Member | null;
  permissions: string;
  threads?: Channel[];
  joined_threads?: Id[];
  verification_level?: number;
  mfa_level?: number;
  raid_protection?: boolean;
  alert_channel_id?: Id | null;
  joins_paused_until?: string | null;
  community?: boolean;
  discoverable?: boolean;
  discovery_category?: string | null;
  discovery_keywords?: string | null;
  rules_channel_id?: Id | null;
  system_channel_id?: Id | null;
  join_messages?: boolean;
  screening?: Screening | null;
  welcome_screen?: WelcomeScreen | null;
  onboarding?: Onboarding | null;
  /** Flares given to the server and the Flare Level they add up to. */
  flare_count?: number;
  flare_level?: number;
  banner_url?: string | null;
  vanity_code?: string | null;
}

export interface Screening {
  enabled: boolean;
  description: string | null;
  rules: string[];
}

export interface WelcomeChannel {
  channel_id: Id;
  description: string;
  emoji: string | null;
}

export interface WelcomeScreen {
  enabled: boolean;
  description: string | null;
  channels: WelcomeChannel[];
}

/** A server listed in discovery. */
export interface DiscoveryServer {
  id: Id;
  name: string;
  icon_url: string | null;
  description: string | null;
  category: string | null;
  keywords: string[];
  member_count: number;
  joined: boolean;
}

export const EventType = { STAGE: 1, VOICE: 2, EXTERNAL: 3 } as const;
export const EventStatus = { SCHEDULED: 1, ACTIVE: 2, COMPLETED: 3, CANCELED: 4 } as const;

export interface ScheduledEvent {
  id: Id;
  server_id: Id;
  channel_id: Id | null;
  creator_id: Id;
  creator?: User | null;
  name: string;
  description: string | null;
  entity_type: number;
  location: string | null;
  start_at: string;
  end_at: string | null;
  status: number;
  recurrence: number;
  user_count: number;
  /** You marked yourself interested. */
  me?: boolean;
}

export interface Reaction {
  emoji: string;
  /** Normal reactions. */
  count: number;
  me: boolean;
  /** Super reactions. */
  burst_count?: number;
  me_burst?: boolean;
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
  /** Voice messages: length in seconds and loudness samples (base64, 0-255 each). */
  duration_secs?: number;
  waveform?: string;
  transcript?: string;
  transcript_status?: "none" | "pending" | "done" | "failed";
}

export interface Embed {
  type: "link" | "image" | "gif" | "automod" | "rich";
  url: string;
  title?: string;
  description?: string;
  site_name?: string;
  color?: string;
  image?: string;
  width?: number;
  height?: number;
  /** Rich embeds, from webhooks. */
  thumbnail?: string;
  author_name?: string;
  author_url?: string;
  author_icon?: string;
  footer_text?: string;
  footer_icon?: string;
  fields?: { name: string; value: string; inline: boolean }[];
  timestamp?: string;
}

export const MessageType = { DEFAULT: 0, PIN: 6, MEMBER_JOIN: 7, AUTOMOD_ALERT: 24 } as const;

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
  thread?: { id: Id; name: string; message_count: number; archived: boolean };
  nonce?: string | null;
  pending?: boolean;
  pinned?: boolean;
  mentions?: Id[];
  mention_roles?: Id[];
  mention_everyone?: boolean;
  poll?: Poll;
  forwarded?: ForwardSnapshot;
  /** Bit flags: MessageFlag.VOICE marks a voice message. */
  flags?: number;
  sticker_items?: StickerItem[];
  webhook_id?: Id;
}

export interface StickerItem {
  id: Id;
  name: string;
  /** 1 PNG, 2 animated PNG, 4 GIF, 5 WebP. */
  format_type: number;
  url: string;
}

export interface Sticker extends StickerItem {
  server_id: Id;
  description: string | null;
  tags: string;
  creator_id: Id | null;
}

export interface SoundboardSound {
  sound_id: Id;
  guild_id?: Id;
  name: string;
  emoji?: string | null;
  volume: number;
  url?: string;
  user_id?: Id | null;
}

export interface Webhook {
  id: Id;
  type: number;
  guild_id: Id;
  channel_id: Id;
  name: string;
  avatar_url: string | null;
  token?: string;
  url?: string;
  user?: User | null;
  /** Type 2 (follower): the announcement channel it copies from. */
  source_channel?: { id: Id; name: string } | null;
  source_guild?: { id: Id; name: string; icon_url: string | null } | null;
}

export const MessageFlag = { CROSSPOSTED: 1, IS_CROSSPOST: 2, VOICE: 1 << 13 } as const;

export interface OnboardingOption {
  id: string;
  title: string;
  description?: string | null;
  emoji?: string | null;
  role_ids: Id[];
}

export interface OnboardingPrompt {
  id: string;
  title: string;
  single_select: boolean;
  required: boolean;
  options: OnboardingOption[];
}

export interface Onboarding {
  enabled: boolean;
  requirements: { account_age_days: number; require_avatar: boolean; require_2fa: boolean };
  prompts: OnboardingPrompt[];
  default_channel_id?: Id | null;
}

export interface OnboardingRequirement {
  key: "account_age" | "avatar" | "mfa";
  met: boolean;
  value?: number;
}

export interface Caption {
  channel_id: Id;
  user_id: Id;
  text: string;
  at: string;
}

export interface PollAnswer {
  id: number;
  text: string;
  emoji?: string | null;
  count: number;
  me: boolean;
}

export interface Poll {
  question: string;
  answers: PollAnswer[];
  allow_multiselect: boolean;
  expires_at: string;
  total: number;
}

/** A copy of a forwarded message, taken when it was forwarded. */
export interface ForwardSnapshot {
  message_id: Id;
  channel_id: Id;
  server_id: Id | null;
  channel_name: string | null;
  content: string;
  author: Pick<User, "id" | "username" | "display_name" | "avatar_url"> | null;
  attachments: Attachment[];
  embeds: Embed[];
  poll_question?: string | null;
  created_at: string;
}

export interface CustomEmoji {
  id: Id;
  server_id: Id;
  name: string;
  url: string;
  animated: boolean;
  creator_id: Id | null;
}

export interface ReadState {
  last_read_id: Id;
  mention_count: number;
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
  self_captions?: boolean;
  suppress?: boolean;
  request_to_speak_timestamp?: string | null;
}

export interface Ready {
  user: Me;
  servers: Server[];
  dms: Channel[];
  relationships: Relationship[];
  presences: { user_id: Id; status: string; activities?: import("./native").Activity[] }[];
  voice_states: VoiceState[];
  voice_enabled: boolean;
  transcription?: { enabled: boolean; live_captions: boolean };
  instance: { name: string; version: string };
  read_states?: ({ channel_id: Id } & ReadState)[];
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
  MANAGE_EVENTS: 1n << 33n,
  CREATE_EVENTS: 1n << 44n,
  MANAGE_THREADS: 1n << 34n,
  CREATE_PUBLIC_THREADS: 1n << 35n,
  CREATE_PRIVATE_THREADS: 1n << 36n,
  SEND_MESSAGES_IN_THREADS: 1n << 38n,
  ADMINISTRATOR: 1n << 3n,
  MANAGE_CHANNELS: 1n << 4n,
  MANAGE_SERVER: 1n << 5n,
  ADD_REACTIONS: 1n << 6n,
  VIEW_CHANNEL: 1n << 10n,
  SEND_MESSAGES: 1n << 11n,
  MANAGE_MESSAGES: 1n << 13n,
  MANAGE_ROLES: 1n << 28n,
  MANAGE_EXPRESSIONS: 1n << 30n,
  MANAGE_WEBHOOKS: 1n << 29n,
  USE_SOUNDBOARD: 1n << 42n,
  MENTION_EVERYONE: 1n << 17n,
  CHANGE_NICKNAME: 1n << 26n,
  MANAGE_NICKNAMES: 1n << 27n,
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
