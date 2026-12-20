// Types for @phoenix-connect/sdk.
import { EventEmitter } from "node:events";
import type { IncomingMessage, ServerResponse } from "node:http";

export const VERSION: string;

export const InteractionType: { readonly Ping: 1; readonly ApplicationCommand: 2; readonly MessageComponent: 3; readonly Autocomplete: 4; readonly ModalSubmit: 5 };
export const ResponseType: {
  readonly Pong: 1;
  readonly ChannelMessage: 4;
  readonly DeferredChannelMessage: 5;
  readonly DeferredUpdateMessage: 6;
  readonly UpdateMessage: 7;
  readonly AutocompleteResult: 8;
  readonly Modal: 9;
};
export const CommandType: { readonly ChatInput: 1; readonly User: 2; readonly Message: 3 };
export const OptionType: {
  readonly Subcommand: 1;
  readonly SubcommandGroup: 2;
  readonly String: 3;
  readonly Integer: 4;
  readonly Boolean: 5;
  readonly User: 6;
  readonly Channel: 7;
  readonly Role: 8;
  readonly Mentionable: 9;
  readonly Number: 10;
  readonly Attachment: 11;
};
export const ComponentType: {
  readonly ActionRow: 1;
  readonly Button: 2;
  readonly StringSelect: 3;
  readonly TextInput: 4;
  readonly UserSelect: 5;
  readonly RoleSelect: 6;
  readonly MentionableSelect: 7;
  readonly ChannelSelect: 8;
};
export const ButtonStyle: { readonly Primary: 1; readonly Secondary: 2; readonly Success: 3; readonly Danger: 4; readonly Link: 5 };
export const TextInputStyle: { readonly Short: 1; readonly Paragraph: 2 };
export const MessageFlags: { readonly SuppressEmbeds: number; readonly Ephemeral: number; readonly Loading: number; readonly VoiceMessage: number };
export const Permissions: Readonly<Record<string, bigint>>;

/** Objects as the Phoenix API returns them. */
export interface User {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  bot?: boolean;
  [key: string]: unknown;
}
export interface Member {
  user: User;
  server_id: string;
  nickname: string | null;
  roles: string[];
  joined_at: string;
  communication_disabled_until: string | null;
  [key: string]: unknown;
}
export interface Channel {
  id: string;
  server_id: string | null;
  type: number;
  name: string | null;
  topic: string | null;
  parent_id: string | null;
  [key: string]: unknown;
}
export interface Server {
  id: string;
  name: string;
  owner_id: string;
  channels?: Channel[];
  roles?: unknown[];
  [key: string]: unknown;
}
export interface Message {
  id: string;
  channel_id: string;
  server_id?: string;
  author: User;
  content: string;
  type: number;
  reply_to_id: string | null;
  created_at: string;
  edited_at: string | null;
  embeds: unknown[];
  attachments: { id: string; filename: string; url: string; content_type: string; size: number }[];
  components?: unknown[];
  mentions: string[];
  flags: number;
  [key: string]: unknown;
}

export interface FileInput {
  name: string;
  data: Blob | Uint8Array | ArrayBuffer | string;
  contentType?: string;
  description?: string;
}
export interface MessageOptions {
  content?: string;
  embeds?: (Embed | object)[];
  embed?: Embed | object;
  components?: object[];
  files?: FileInput[];
  /** Message (or its id) to reply to. */
  reply?: string | { id: string };
  mentionReply?: boolean;
  /** Interactions only: show the reply only to the user. */
  ephemeral?: boolean;
  flags?: number;
  poll?: { question: string; answers: { text: string; emoji?: string }[]; duration?: number; allow_multiselect?: boolean };
  stickerIds?: string[];
  nonce?: string;
  allowedMentions?: object;
}
export type MessageInput = string | MessageOptions;

export class PhoenixError extends Error {
  status: number;
  code?: string;
  body: unknown;
  method: string;
  path: string;
}

export interface RequestOptions {
  body?: unknown;
  form?: FormData;
  reason?: string;
  auth?: boolean;
  query?: Record<string, unknown>;
}

export class REST {
  constructor(options: { baseUrl: string; token?: string; retries?: number; userAgent?: string });
  baseUrl: string;
  api: string;
  setToken(token: string): this;
  request<T = any>(method: string, path: string, opts?: RequestOptions): Promise<T>;
  get<T = any>(path: string, opts?: RequestOptions): Promise<T>;
  post<T = any>(path: string, body?: unknown, opts?: RequestOptions): Promise<T>;
  patch<T = any>(path: string, body?: unknown, opts?: RequestOptions): Promise<T>;
  put<T = any>(path: string, body?: unknown, opts?: RequestOptions): Promise<T>;
  delete<T = any>(path: string, opts?: RequestOptions): Promise<T>;
  upload(channelId: string, file: FileInput): Promise<{ id: string; url: string; filename: string }>;
}

export class Gateway extends EventEmitter {
  constructor(options: { baseUrl: string; token: string; reconnect?: boolean; WebSocketImpl?: unknown });
  connect(): Promise<any>;
  send(frame: object): void;
  setStatus(status: "online" | "idle" | "dnd" | "invisible"): void;
  close(): void;
  on(event: "dispatch", listener: (type: string, data: any) => void): this;
  on(event: "close", listener: (code: number, reason: string) => void): this;
  on(event: "reconnecting", listener: (delayMs: number) => void): this;
  on(event: "error", listener: (error: Error) => void): this;
  on(event: string, listener: (...args: any[]) => void): this;
}

export class Interaction {
  client: Client;
  raw: any;
  id: string;
  application_id: string;
  type: number;
  token: string;
  data: any;
  channel_id: string;
  guild_id?: string;
  member?: any;
  message?: Message;
  user: User;
  responded: boolean;
  subcommandPath: string[];
  readonly commandName: string | undefined;
  readonly customId: string | undefined;
  readonly values: string[];
  readonly subcommand: string;
  readonly options: Record<string, unknown>;
  readonly focused: { name: string; value: unknown } | null;
  isCommand(): boolean;
  isComponent(): boolean;
  isButton(): boolean;
  isSelectMenu(): boolean;
  isModalSubmit(): boolean;
  isAutocomplete(): boolean;
  option<T = any>(name: string, fallback?: T): T;
  field(customId: string): string | undefined;
  reply(opts: MessageInput): Promise<unknown>;
  defer(opts?: { ephemeral?: boolean }): Promise<unknown>;
  deferUpdate(): Promise<unknown>;
  update(opts: MessageInput): Promise<unknown>;
  respond(choices: (string | number | { name: string; value: string | number })[]): Promise<unknown>;
  showModal(modal: object): Promise<unknown>;
  followUp(opts: MessageInput): Promise<Message>;
  editReply(opts: MessageInput): Promise<Message>;
  deleteReply(): Promise<null>;
}

export type Handler = (interaction: Interaction) => unknown | Promise<unknown>;

export interface CommandDefinition {
  name: string;
  description?: string;
  type?: number;
  options?: object[];
  default_member_permissions?: string | null;
  dm_permission?: boolean;
  nsfw?: boolean;
}

export class Client extends EventEmitter {
  constructor(options: { baseUrl: string; token: string; status?: "online" | "idle" | "dnd" | "invisible" });
  rest: REST;
  gateway: Gateway | null;
  user: User | null;
  application: { id: string; flags?: number } | null;
  servers: Map<string, Server>;
  channels: Map<string, Channel>;
  login(): Promise<any>;
  destroy(): void;
  handleInteraction(data: any, respond?: (payload: object) => Promise<unknown>): Promise<Interaction>;
  command(definition: string | CommandDefinition, fn: Handler): this;
  component(id: string | RegExp, fn: Handler): this;
  modal(id: string | RegExp, fn: Handler): this;
  autocomplete(commandName: string, fn: Handler): this;
  syncCommands(serverId?: string): Promise<unknown[]>;
  send(channelId: string, opts: MessageInput): Promise<Message>;
  reply(message: { id: string; channel_id: string }, opts: MessageInput): Promise<Message>;
  edit(channelId: string, messageId: string, opts: MessageInput): Promise<Message>;
  deleteMessage(channelId: string, messageId: string, reason?: string): Promise<unknown>;
  react(channelId: string, messageId: string, emoji: string): Promise<unknown>;
  messages(channelId: string, query?: { before?: string; after?: string; around?: string; limit?: number }): Promise<Message[]>;
  typing(channelId: string): Promise<unknown>;
  dm(userId: string): Promise<Channel>;
  member(serverId: string, userId: string): Promise<Member | null>;
  members(serverId: string, opts?: { after?: string; limit?: number }): Promise<Member[]>;
  addRole(serverId: string, userId: string, roleId: string, reason?: string): Promise<unknown>;
  removeRole(serverId: string, userId: string, roleId: string, reason?: string): Promise<unknown>;
  kick(serverId: string, userId: string, reason?: string): Promise<unknown>;
  ban(serverId: string, userId: string, opts?: { reason?: string; deleteMessageSeconds?: number }): Promise<unknown>;
  timeout(serverId: string, userId: string, seconds: number, reason?: string): Promise<Member>;
  setStatus(status: "online" | "idle" | "dnd" | "invisible"): void;

  on(event: "ready", listener: (client: this) => void): this;
  on(event: "messageCreate" | "messageUpdate", listener: (message: Message) => void): this;
  on(event: "messageDelete", listener: (data: { id: string; channel_id: string; server_id?: string }) => void): this;
  on(event: "interactionCreate", listener: (interaction: Interaction) => void): this;
  on(event: "serverCreate" | "serverUpdate", listener: (server: Server) => void): this;
  on(event: "serverDelete", listener: (data: { id: string }) => void): this;
  on(event: "channelCreate" | "channelUpdate" | "channelDelete", listener: (channel: Channel) => void): this;
  on(event: "memberAdd" | "memberUpdate", listener: (member: Member) => void): this;
  on(event: "memberRemove", listener: (data: { server_id: string; user: User }) => void): this;
  on(event: "reactionAdd" | "reactionRemove", listener: (data: { message_id: string; channel_id: string; user_id: string; emoji: string }) => void): this;
  on(event: "dispatch", listener: (type: string, data: any) => void): this;
  on(event: "reconnecting", listener: (delayMs: number) => void): this;
  on(event: "error", listener: (error: Error) => void): this;
  on(event: string, listener: (...args: any[]) => void): this;
}

export function verifySignature(publicKeyHex: string, signatureHex: string, timestamp: string, rawBody: Uint8Array | string): boolean;
export function interactionsHandler(options: {
  publicKey: string;
  client?: Client;
  onInteraction?: (body: any, respond: (payload: object) => Promise<unknown>) => unknown;
}): (req: IncomingMessage, res: ServerResponse) => void;

export class Embed {
  constructor(data?: object);
  data: Record<string, any>;
  title(t: string): this;
  description(d: string): this;
  url(u: string): this;
  color(c: number | string): this;
  field(name: string, value: unknown, inline?: boolean): this;
  author(name: string, opts?: { url?: string; iconUrl?: string }): this;
  footer(text: string, iconUrl?: string): this;
  image(url: string): this;
  thumbnail(url: string): this;
  timestamp(t?: Date | string | number): this;
  toJSON(): object;
}
export function row(...components: object[]): { type: 1; components: object[] };
export function button(opts: { label?: string; customId?: string; style?: number; url?: string; emoji?: string | object; disabled?: boolean }): object;
export function select(opts: {
  customId: string;
  options?: (string | { label: string; value: string; description?: string; emoji?: object; default?: boolean })[];
  placeholder?: string;
  min?: number;
  max?: number;
  kind?: "string" | "user" | "role" | "mentionable" | "channel";
  disabled?: boolean;
}): object;
export function textInput(opts: {
  customId: string;
  label: string;
  style?: number;
  required?: boolean;
  placeholder?: string;
  value?: string;
  minLength?: number;
  maxLength?: number;
}): object;
export function modal(opts: { customId: string; title: string; inputs: object[] }): object;
export function option(type: number, name: string, description: string, extra?: object): object;
export function timestamp(date: Date | string | number, style?: "t" | "T" | "d" | "D" | "f" | "F" | "R"): string;
export const mention: { user(id: string): string; role(id: string): string; channel(id: string): string };
