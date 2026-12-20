// Phoenix Connect JavaScript SDK (phoenix.js).
// Zero dependencies. Needs Node 22+ (global fetch, WebSocket, FormData) or a modern browser/Deno/Bun.

import { EventEmitter } from "node:events";
import crypto from "node:crypto";

export const VERSION = "0.1.0";

// ---------- Constants (same numbers as Discord) ----------

export const InteractionType = Object.freeze({ Ping: 1, ApplicationCommand: 2, MessageComponent: 3, Autocomplete: 4, ModalSubmit: 5 });
export const ResponseType = Object.freeze({
  Pong: 1,
  ChannelMessage: 4,
  DeferredChannelMessage: 5,
  DeferredUpdateMessage: 6,
  UpdateMessage: 7,
  AutocompleteResult: 8,
  Modal: 9,
});
export const CommandType = Object.freeze({ ChatInput: 1, User: 2, Message: 3 });
export const OptionType = Object.freeze({
  Subcommand: 1,
  SubcommandGroup: 2,
  String: 3,
  Integer: 4,
  Boolean: 5,
  User: 6,
  Channel: 7,
  Role: 8,
  Mentionable: 9,
  Number: 10,
  Attachment: 11,
});
export const ComponentType = Object.freeze({
  ActionRow: 1,
  Button: 2,
  StringSelect: 3,
  TextInput: 4,
  UserSelect: 5,
  RoleSelect: 6,
  MentionableSelect: 7,
  ChannelSelect: 8,
});
export const ButtonStyle = Object.freeze({ Primary: 1, Secondary: 2, Success: 3, Danger: 4, Link: 5 });
export const TextInputStyle = Object.freeze({ Short: 1, Paragraph: 2 });
export const MessageFlags = Object.freeze({ SuppressEmbeds: 1 << 2, Ephemeral: 1 << 6, Loading: 1 << 7, VoiceMessage: 1 << 13 });
export const Permissions = Object.freeze({
  CreateInvite: 1n << 0n,
  KickMembers: 1n << 1n,
  BanMembers: 1n << 2n,
  Administrator: 1n << 3n,
  ManageChannels: 1n << 4n,
  ManageServer: 1n << 5n,
  AddReactions: 1n << 6n,
  ViewAuditLog: 1n << 7n,
  ViewChannel: 1n << 10n,
  SendMessages: 1n << 11n,
  ManageMessages: 1n << 13n,
  EmbedLinks: 1n << 14n,
  AttachFiles: 1n << 15n,
  ReadMessageHistory: 1n << 16n,
  MentionEveryone: 1n << 17n,
  Connect: 1n << 20n,
  Speak: 1n << 21n,
  ManageNicknames: 1n << 27n,
  ManageRoles: 1n << 28n,
  ManageWebhooks: 1n << 29n,
  ManageExpressions: 1n << 30n,
  ModerateMembers: 1n << 40n,
});

// ---------- Errors ----------

export class PhoenixError extends Error {
  constructor(status, body, method, path) {
    super(body?.message ?? `${method} ${path} failed with ${status}`);
    this.name = "PhoenixError";
    this.status = status;
    this.code = body?.code;
    this.body = body;
    this.method = method;
    this.path = path;
  }
}

// ---------- REST ----------

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function authHeader(token) {
  if (!token) return undefined;
  if (token.startsWith("Bot ") || token.startsWith("Bearer ")) return token;
  return token.startsWith("phx_") ? `Bearer ${token}` : `Bot ${token}`;
}

/** Talks to the Phoenix REST API (`/api/v1`). */
export class REST {
  /**
   * @param {{ baseUrl: string, token?: string, retries?: number, userAgent?: string }} options
   */
  constructor({ baseUrl, token, retries = 3, userAgent } = {}) {
    if (!baseUrl) throw new TypeError("baseUrl is required, e.g. https://chat.example.com");
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.api = `${this.baseUrl}/api/v1`;
    this.token = token;
    this.retries = retries;
    this.userAgent = userAgent ?? `PhoenixSDK (js, ${VERSION})`;
  }

  setToken(token) {
    this.token = token;
    return this;
  }

  /**
   * @param {string} method
   * @param {string} path  e.g. "/channels/123/messages"
   * @param {{ body?: unknown, form?: FormData, reason?: string, auth?: boolean, query?: Record<string, unknown> }} [opts]
   */
  async request(method, path, opts = {}) {
    const headers = { "user-agent": this.userAgent };
    const auth = opts.auth === false ? undefined : authHeader(this.token);
    if (auth) headers.authorization = auth;
    if (opts.reason) headers["x-audit-log-reason"] = encodeURIComponent(opts.reason);
    let body;
    if (opts.form) body = opts.form;
    else if (opts.body !== undefined) {
      headers["content-type"] = "application/json";
      body = JSON.stringify(opts.body);
    }
    let url = this.api + path;
    if (opts.query) {
      const q = new URLSearchParams();
      for (const [k, v] of Object.entries(opts.query)) if (v !== undefined && v !== null) q.set(k, String(v));
      const s = q.toString();
      if (s) url += (url.includes("?") ? "&" : "?") + s;
    }
    for (let attempt = 0; ; attempt++) {
      const res = await fetch(url, { method, headers, body });
      if (res.status === 204) return null;
      const text = await res.text();
      let json = null;
      try {
        json = text ? JSON.parse(text) : null;
      } catch {
        json = { message: text };
      }
      if (res.status === 429 && attempt < this.retries) {
        const wait = Number(json?.retry_after ?? res.headers.get("retry-after") ?? 1);
        await sleep(Math.min(wait, 60) * 1000);
        continue;
      }
      if (res.status >= 500 && attempt < this.retries && method === "GET") {
        await sleep(500 * 2 ** attempt);
        continue;
      }
      if (!res.ok) throw new PhoenixError(res.status, json, method, path);
      return json;
    }
  }

  get(path, opts) {
    return this.request("GET", path, opts);
  }
  post(path, body, opts) {
    return this.request("POST", path, { ...opts, body });
  }
  patch(path, body, opts) {
    return this.request("PATCH", path, { ...opts, body });
  }
  put(path, body, opts) {
    return this.request("PUT", path, { ...opts, body });
  }
  delete(path, opts) {
    return this.request("DELETE", path, opts);
  }

  /** Upload a file into a channel. Returns the attachment (use its id in `attachment_ids`). */
  async upload(channelId, file) {
    const form = new FormData();
    const data = file.data instanceof Blob ? file.data : new Blob([file.data], { type: file.contentType ?? "application/octet-stream" });
    form.append("file", data, file.name);
    if (file.description) form.append("description", file.description);
    return this.request("POST", `/channels/${channelId}/attachments`, { form });
  }
}

/**
 * Turn a string or options into a Phoenix message body.
 * Options: content, embeds, components, files [{ name, data, description }], reply (message id),
 * mentionReply, ephemeral, poll, stickerIds, nonce.
 */
function messageBody(opts) {
  const o = typeof opts === "string" ? { content: opts } : { ...opts };
  const body = {};
  if (o.content !== undefined) body.content = o.content;
  if (o.embeds) body.embeds = o.embeds.map(toJSON);
  if (o.embed) body.embeds = [toJSON(o.embed)];
  if (o.components) body.components = o.components.map(toJSON);
  if (o.reply) body.reply_to_id = typeof o.reply === "string" ? o.reply : o.reply.id;
  if (o.mentionReply !== undefined) body.mention_reply = o.mentionReply;
  if (o.poll) body.poll = o.poll;
  if (o.stickerIds) body.sticker_ids = o.stickerIds;
  if (o.nonce) body.nonce = o.nonce;
  if (o.allowedMentions) body.allowed_mentions = o.allowedMentions;
  let flags = o.flags ?? 0;
  if (o.ephemeral) flags |= MessageFlags.Ephemeral;
  if (flags) body.flags = flags;
  return { body, files: o.files ?? [] };
}

const toJSON = (x) => (x && typeof x.toJSON === "function" ? x.toJSON() : x);

// ---------- Gateway ----------

/** The Phoenix gateway (`/gateway`): hello, identify, heartbeats, dispatches, and reconnects. */
export class Gateway extends EventEmitter {
  constructor({ baseUrl, token, reconnect = true, WebSocketImpl } = {}) {
    super();
    this.url = baseUrl.replace(/\/+$/, "").replace(/^http/, "ws") + "/gateway";
    this.token = token;
    this.reconnect = reconnect;
    this.WebSocket = WebSocketImpl ?? globalThis.WebSocket;
    if (!this.WebSocket) throw new Error("No WebSocket available. Use Node 22+ or pass WebSocketImpl.");
    this.seq = 0;
    this.ws = null;
    this.timer = null;
    this.attempts = 0;
    this.stopped = false;
    this.lastAck = true;
  }

  connect() {
    this.stopped = false;
    return new Promise((resolve, reject) => {
      let readyOnce = false;
      const open = () => {
        const ws = new this.WebSocket(this.url);
        this.ws = ws;
        ws.onmessage = (e) => {
          let f;
          try {
            f = JSON.parse(typeof e.data === "string" ? e.data : Buffer.from(e.data).toString());
          } catch {
            return;
          }
          if (f.op === "hello") {
            this.lastAck = true;
            const every = f.d?.heartbeat_interval ?? 41250;
            clearInterval(this.timer);
            this.timer = setInterval(() => this.beat(), every);
            // Session tokens go as they are; bot tokens with the "Bot " prefix.
            this.send({ op: "identify", d: { token: authHeader(this.token).replace(/^Bearer /, "") } });
          } else if (f.op === "heartbeat_ack") {
            this.lastAck = true;
          } else if (f.op === "dispatch") {
            this.seq = f.s ?? this.seq;
            if (f.t === "READY") {
              this.attempts = 0;
              if (!readyOnce) {
                readyOnce = true;
                resolve(f.d);
              }
            }
            this.emit("dispatch", f.t, f.d);
          } else if (f.op === "error") {
            this.emit("error", new Error(f.d?.message ?? "gateway error"));
          }
        };
        ws.onclose = (e) => {
          clearInterval(this.timer);
          this.emit("close", e.code, e.reason);
          // 4004: bad token. Don't hammer the server with it.
          if (e.code === 4004) {
            const err = new Error("Authentication failed: check your bot token.");
            if (!readyOnce) reject(err);
            else this.emit("error", err);
            return;
          }
          if (this.stopped || !this.reconnect) return;
          const delay = Math.min(30_000, 1000 * 2 ** this.attempts++) + Math.random() * 500;
          this.emit("reconnecting", delay);
          setTimeout(open, delay);
        };
        ws.onerror = () => {};
      };
      open();
    });
  }

  beat() {
    if (!this.lastAck) {
      // No answer to the last heartbeat: the connection is dead. Reconnect.
      try {
        this.ws?.close(4000, "zombie connection");
      } catch {}
      return;
    }
    this.lastAck = false;
    this.send({ op: "heartbeat", d: this.seq });
  }

  send(frame) {
    if (this.ws?.readyState === 1) this.ws.send(JSON.stringify(frame));
  }

  /** "online", "idle", "dnd", or "invisible". */
  setStatus(status) {
    this.send({ op: "presence_update", d: { status } });
  }

  close() {
    this.stopped = true;
    clearInterval(this.timer);
    try {
      this.ws?.close(1000);
    } catch {}
  }
}

// ---------- Interactions ----------

function findOptions(options) {
  // Walk into subcommand groups and subcommands.
  let list = options ?? [];
  const path = [];
  while (list.length === 1 && (list[0].type === OptionType.Subcommand || list[0].type === OptionType.SubcommandGroup)) {
    path.push(list[0].name);
    list = list[0].options ?? [];
  }
  return { path, list };
}

/** One interaction: a slash command, a click, a menu pick, a form submit, or autocomplete. */
export class Interaction {
  constructor(client, data, respond) {
    this.client = client;
    this.raw = data;
    Object.assign(this, data);
    this.user = data.member?.user ?? data.user;
    this._respondHttp = respond;
    this.responded = false;
    const { path, list } = findOptions(data.data?.options);
    this.subcommandPath = path;
    this._options = list;
  }

  get commandName() {
    return this.data?.name;
  }
  get customId() {
    return this.data?.custom_id;
  }
  /** Values picked in a select menu. */
  get values() {
    return this.data?.values ?? [];
  }
  /** "group sub" or "sub" for subcommands, otherwise "". */
  get subcommand() {
    return this.subcommandPath.join(" ");
  }
  isCommand() {
    return this.type === InteractionType.ApplicationCommand;
  }
  isComponent() {
    return this.type === InteractionType.MessageComponent;
  }
  isButton() {
    return this.isComponent() && this.data?.component_type === ComponentType.Button;
  }
  isSelectMenu() {
    return this.isComponent() && this.data?.component_type !== ComponentType.Button;
  }
  isModalSubmit() {
    return this.type === InteractionType.ModalSubmit;
  }
  isAutocomplete() {
    return this.type === InteractionType.Autocomplete;
  }

  /** The value of an option (users, roles, and channels come back resolved when possible). */
  option(name, fallback = undefined) {
    const o = this._options.find((x) => x.name === name);
    if (!o) return fallback;
    const r = this.data?.resolved ?? {};
    switch (o.type) {
      case OptionType.User:
        return r.users?.[o.value] ? { ...r.users[o.value], member: r.members?.[o.value] } : o.value;
      case OptionType.Role:
        return r.roles?.[o.value] ?? o.value;
      case OptionType.Channel:
        return r.channels?.[o.value] ?? o.value;
      case OptionType.Attachment:
        return r.attachments?.[o.value] ?? o.value;
      default:
        return o.value;
    }
  }
  /** All options as { name: value }. */
  get options() {
    return Object.fromEntries(this._options.map((o) => [o.name, this.option(o.name)]));
  }
  /** The option being typed in (autocomplete). */
  get focused() {
    const o = this._options.find((x) => x.focused);
    return o ? { name: o.name, value: o.value } : null;
  }
  /** A text input's value from a submitted form. */
  field(customId) {
    for (const row of this.data?.components ?? []) for (const c of row.components ?? []) if (c.custom_id === customId) return c.value;
    return undefined;
  }

  async _callback(type, data) {
    if (this.responded) throw new Error("This interaction was already answered. Use followUp() or editReply().");
    this.responded = true;
    const payload = data === undefined ? { type } : { type, data };
    if (this._respondHttp) return this._respondHttp(payload);
    return this.client.rest.request("POST", `/interactions/${this.id}/${this.token}/callback`, { body: payload, auth: false });
  }

  /** Answer with a message. `ephemeral: true` shows it only to the user. */
  reply(opts) {
    return this._callback(ResponseType.ChannelMessage, messageBody(opts).body);
  }
  /** Show "thinking…" and answer later with editReply() or followUp() (within 15 minutes). */
  defer({ ephemeral = false } = {}) {
    return this._callback(ResponseType.DeferredChannelMessage, ephemeral ? { flags: MessageFlags.Ephemeral } : undefined);
  }
  /** Components only: acknowledge the click and edit the message later. */
  deferUpdate() {
    return this._callback(ResponseType.DeferredUpdateMessage);
  }
  /** Components only: edit the message the component is on. */
  update(opts) {
    return this._callback(ResponseType.UpdateMessage, messageBody(opts).body);
  }
  /** Autocomplete: up to 25 choices, as strings or { name, value }. */
  respond(choices) {
    return this._callback(ResponseType.AutocompleteResult, {
      choices: choices.slice(0, 25).map((c) => (typeof c === "object" ? c : { name: String(c), value: c })),
    });
  }
  /** Open a pop-up form. */
  showModal(modal) {
    return this._callback(ResponseType.Modal, toJSON(modal));
  }

  /** Send another message (after replying or deferring). */
  followUp(opts) {
    return this.client.rest.request("POST", `/webhooks/${this.application_id}/${this.token}`, { body: messageBody(opts).body, auth: false });
  }
  editReply(opts) {
    return this.client.rest.request("PATCH", `/webhooks/${this.application_id}/${this.token}/messages/@original`, {
      body: messageBody(opts).body,
      auth: false,
    });
  }
  deleteReply() {
    return this.client.rest.request("DELETE", `/webhooks/${this.application_id}/${this.token}/messages/@original`, { auth: false });
  }
}

// ---------- Signatures (HTTP interactions) ----------

const ED25519_SPKI_PREFIX = Buffer.from("302a300506032b6570032100", "hex");

/** Check the `X-Signature-Ed25519` header of an interaction Phoenix sent to your endpoint. */
export function verifySignature(publicKeyHex, signatureHex, timestamp, rawBody) {
  try {
    const key = crypto.createPublicKey({ key: Buffer.concat([ED25519_SPKI_PREFIX, Buffer.from(publicKeyHex, "hex")]), format: "der", type: "spki" });
    const msg = Buffer.concat([Buffer.from(String(timestamp)), Buffer.isBuffer(rawBody) ? rawBody : Buffer.from(rawBody)]);
    return crypto.verify(null, msg, key, Buffer.from(signatureHex, "hex"));
  } catch {
    return false;
  }
}

// ---------- Client ----------

/**
 * A bot. Connects to the gateway, keeps a cache of servers and channels, and routes interactions
 * to the handlers you register with command(), component(), modal(), and autocomplete().
 *
 * Events: ready, messageCreate, messageUpdate, messageDelete, interactionCreate, serverCreate,
 * serverDelete, memberAdd, memberRemove, reactionAdd, reactionRemove, dispatch (every event), error.
 */
export class Client extends EventEmitter {
  /**
   * @param {{ baseUrl: string, token: string, status?: string }} options
   */
  constructor({ baseUrl, token, status } = {}) {
    super();
    if (!token) throw new TypeError("token is required (make one in the developer portal, Bot tab)");
    this.baseUrl = baseUrl;
    this.token = token;
    this.status = status;
    this.rest = new REST({ baseUrl, token });
    this.gateway = null;
    this.user = null;
    this.application = null;
    /** @type {Map<string, any>} */
    this.servers = new Map();
    /** @type {Map<string, any>} */
    this.channels = new Map();
    this._commands = new Map();
    this._components = [];
    this._modals = [];
    this._autocomplete = new Map();
  }

  /** Connect to the gateway. Resolves with READY. */
  async login() {
    this.gateway = new Gateway({ baseUrl: this.baseUrl, token: this.token });
    this.gateway.on("dispatch", (t, d) => this._dispatch(t, d));
    this.gateway.on("error", (e) => this.emit("error", e));
    this.gateway.on("reconnecting", (ms) => this.emit("reconnecting", ms));
    const ready = await this.gateway.connect();
    if (this.status) this.gateway.setStatus(this.status);
    return ready;
  }

  destroy() {
    this.gateway?.close();
  }

  _cacheServer(s) {
    this.servers.set(s.id, s);
    for (const c of s.channels ?? []) this.channels.set(c.id, c);
    for (const c of s.threads ?? []) this.channels.set(c.id, c);
  }

  _dispatch(t, d) {
    this.emit("dispatch", t, d);
    switch (t) {
      case "READY":
        this.user = d.user;
        this.application = d.application ?? { id: d.user?.id };
        this.servers.clear();
        this.channels.clear();
        for (const s of d.servers ?? []) this._cacheServer(s);
        for (const c of d.dms ?? []) this.channels.set(c.id, c);
        this.emit("ready", this);
        break;
      case "SERVER_CREATE":
        this._cacheServer(d);
        this.emit("serverCreate", d);
        break;
      case "SERVER_UPDATE":
        this.servers.set(d.id, { ...this.servers.get(d.id), ...d });
        this.emit("serverUpdate", d);
        break;
      case "SERVER_DELETE":
        for (const c of this.servers.get(d.id)?.channels ?? []) this.channels.delete(c.id);
        this.servers.delete(d.id);
        this.emit("serverDelete", d);
        break;
      case "CHANNEL_CREATE":
      case "CHANNEL_UPDATE":
      case "THREAD_CREATE":
      case "THREAD_UPDATE":
        this.channels.set(d.id, d);
        this.emit(t === "CHANNEL_CREATE" || t === "THREAD_CREATE" ? "channelCreate" : "channelUpdate", d);
        break;
      case "CHANNEL_DELETE":
      case "THREAD_DELETE":
        this.channels.delete(d.id);
        this.emit("channelDelete", d);
        break;
      case "MESSAGE_CREATE":
        this.emit("messageCreate", d);
        break;
      case "MESSAGE_UPDATE":
        this.emit("messageUpdate", d);
        break;
      case "MESSAGE_DELETE":
        this.emit("messageDelete", d);
        break;
      case "MEMBER_ADD":
        this.emit("memberAdd", d);
        break;
      case "MEMBER_UPDATE":
        this.emit("memberUpdate", d);
        break;
      case "MEMBER_REMOVE":
        this.emit("memberRemove", d);
        break;
      case "REACTION_ADD":
        this.emit("reactionAdd", d);
        break;
      case "REACTION_REMOVE":
        this.emit("reactionRemove", d);
        break;
      case "INTERACTION_CREATE":
        this.handleInteraction(d).catch((e) => this.emit("error", e));
        break;
    }
  }

  /**
   * Run the handlers for an interaction. Called for you on the gateway; call it yourself from an
   * HTTP endpoint (see interactionsHandler()) with a `respond` function for the HTTP reply.
   */
  async handleInteraction(data, respond) {
    const ix = new Interaction(this, data, respond);
    this.emit("interactionCreate", ix);
    let handler;
    if (ix.isCommand()) handler = this._commands.get(ix.commandName);
    else if (ix.isAutocomplete()) handler = this._autocomplete.get(ix.commandName);
    else if (ix.isComponent()) handler = this._components.find((h) => match(h.id, ix.customId))?.fn;
    else if (ix.isModalSubmit()) handler = this._modals.find((h) => match(h.id, ix.customId))?.fn;
    if (!handler) return ix;
    try {
      await handler(ix);
    } catch (e) {
      this.emit("error", e);
      if (!ix.responded && !ix.isAutocomplete()) await ix.reply({ content: "Something went wrong running that.", ephemeral: true }).catch(() => {});
    }
    return ix;
  }

  /**
   * Handle a command. `definition` is a command object (name, description, options, ...) or just
   * a name; registered definitions are sent by syncCommands().
   */
  command(definition, fn) {
    const def = typeof definition === "string" ? { name: definition, description: definition } : toJSON(definition);
    this._commands.set(def.name, fn);
    this._defs ??= new Map();
    this._defs.set(def.name, def);
    return this;
  }
  /** Handle clicks and menu picks whose custom_id equals `id` (or matches it, if a RegExp). */
  component(id, fn) {
    this._components.push({ id, fn });
    return this;
  }
  /** Handle form submits whose custom_id equals `id` (or matches it, if a RegExp). */
  modal(id, fn) {
    this._modals.push({ id, fn });
    return this;
  }
  /** Handle autocomplete for a command. */
  autocomplete(commandName, fn) {
    this._autocomplete.set(commandName, fn);
    return this;
  }

  /**
   * Replace the app's commands with the ones registered with command(). Pass a server id to
   * register them in one server only (they show up instantly; good while developing).
   */
  async syncCommands(serverId) {
    const appId = this.application?.id ?? (await this.rest.get("/applications/@me")).id;
    const defs = [...(this._defs?.values() ?? [])];
    const path = serverId ? `/applications/${appId}/servers/${serverId}/commands` : `/applications/${appId}/commands`;
    return this.rest.put(path, defs);
  }

  // ----- Shortcuts for common REST calls -----

  /** Send a message. `opts` is a string or { content, embeds, components, files, reply, ... }. */
  async send(channelId, opts) {
    const { body, files } = messageBody(opts);
    if (files.length) {
      const atts = await Promise.all(files.map((f) => this.rest.upload(channelId, f)));
      body.attachment_ids = atts.map((a) => a.id);
    }
    return this.rest.post(`/channels/${channelId}/messages`, body);
  }
  /** Reply to a message object. */
  reply(message, opts) {
    const o = typeof opts === "string" ? { content: opts } : opts;
    return this.send(message.channel_id, { ...o, reply: message.id });
  }
  edit(channelId, messageId, opts) {
    return this.rest.patch(`/channels/${channelId}/messages/${messageId}`, messageBody(opts).body);
  }
  deleteMessage(channelId, messageId, reason) {
    return this.rest.delete(`/channels/${channelId}/messages/${messageId}`, { reason });
  }
  react(channelId, messageId, emoji) {
    return this.rest.put(`/channels/${channelId}/messages/${messageId}/reactions/${encodeURIComponent(emoji)}/@me`);
  }
  messages(channelId, query = {}) {
    return this.rest.get(`/channels/${channelId}/messages`, { query });
  }
  typing(channelId) {
    return this.rest.post(`/channels/${channelId}/typing`);
  }
  /** Open a DM with a user and return the channel. */
  dm(userId) {
    return this.rest.post("/users/@me/channels", { recipient_ids: [userId] });
  }
  /** One member of a server, or null. */
  async member(serverId, userId) {
    // Members are listed in id order, so start just before this one.
    const after = (BigInt(userId) - 1n).toString();
    const [m] = await this.rest.get(`/servers/${serverId}/members`, { query: { after, limit: 1 } });
    return m?.user?.id === userId ? m : null;
  }
  /** Members of a server, 1000 at a time (pass `after` to page). */
  members(serverId, { after, limit = 1000 } = {}) {
    return this.rest.get(`/servers/${serverId}/members`, { query: { after, limit } });
  }
  addRole(serverId, userId, roleId, reason) {
    return this.rest.put(`/servers/${serverId}/members/${userId}/roles/${roleId}`, undefined, { reason });
  }
  removeRole(serverId, userId, roleId, reason) {
    return this.rest.delete(`/servers/${serverId}/members/${userId}/roles/${roleId}`, { reason });
  }
  kick(serverId, userId, reason) {
    return this.rest.delete(`/servers/${serverId}/members/${userId}`, { reason });
  }
  ban(serverId, userId, { reason, deleteMessageSeconds = 0 } = {}) {
    return this.rest.put(`/servers/${serverId}/bans/${userId}`, { delete_message_seconds: deleteMessageSeconds }, { reason });
  }
  timeout(serverId, userId, seconds, reason) {
    return this.rest.put(`/servers/${serverId}/members/${userId}/timeout`, { seconds }, { reason });
  }
  setStatus(status) {
    this.status = status;
    this.gateway?.setStatus(status);
  }
}

function match(id, customId) {
  return id instanceof RegExp ? id.test(customId ?? "") : id === customId;
}

/**
 * A Node `http` request listener for an interactions endpoint URL. Verifies signatures, answers
 * PINGs, and hands everything else to `client.handleInteraction()` (or your own `onInteraction`).
 *
 *   http.createServer(interactionsHandler({ publicKey, client })).listen(3000)
 */
export function interactionsHandler({ publicKey, client, onInteraction }) {
  if (!publicKey) throw new TypeError("publicKey is required (developer portal, General tab)");
  return (req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", async () => {
      const raw = Buffer.concat(chunks);
      const sig = req.headers["x-signature-ed25519"];
      const ts = req.headers["x-signature-timestamp"];
      if (!sig || !ts || !verifySignature(publicKey, sig, ts, raw)) {
        res.writeHead(401).end("invalid request signature");
        return;
      }
      let body;
      try {
        body = JSON.parse(raw.toString());
      } catch {
        res.writeHead(400).end("bad json");
        return;
      }
      if (body.type === InteractionType.Ping) {
        res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ type: ResponseType.Pong }));
        return;
      }
      let answered = false;
      const respond = async (payload) => {
        answered = true;
        res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(payload));
        return null;
      };
      try {
        if (onInteraction) await onInteraction(body, respond);
        else if (client) await client.handleInteraction(body, respond);
      } finally {
        // Nothing answered in time: acknowledge so the user isn't left waiting.
        if (!answered && !res.headersSent) {
          res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ type: ResponseType.DeferredUpdateMessage }));
        }
      }
    });
  };
}

// ---------- Builders ----------

/** Rich embed. */
export class Embed {
  constructor(data = {}) {
    this.data = { ...data };
  }
  title(t) {
    this.data.title = t;
    return this;
  }
  description(d) {
    this.data.description = d;
    return this;
  }
  url(u) {
    this.data.url = u;
    return this;
  }
  color(c) {
    this.data.color = typeof c === "string" ? parseInt(c.replace("#", ""), 16) : c;
    return this;
  }
  field(name, value, inline = false) {
    (this.data.fields ??= []).push({ name, value: String(value), inline });
    return this;
  }
  author(name, opts = {}) {
    this.data.author = { name, url: opts.url, icon_url: opts.iconUrl };
    return this;
  }
  footer(text, iconUrl) {
    this.data.footer = { text, icon_url: iconUrl };
    return this;
  }
  image(url) {
    this.data.image = { url };
    return this;
  }
  thumbnail(url) {
    this.data.thumbnail = { url };
    return this;
  }
  timestamp(t = new Date()) {
    this.data.timestamp = new Date(t).toISOString();
    return this;
  }
  toJSON() {
    return this.data;
  }
}

/** A row of up to 5 buttons, or one select menu. */
export const row = (...components) => ({ type: ComponentType.ActionRow, components: components.map(toJSON) });

/** A button. Give `customId` (and a style) or `url` (a link button). */
export function button({ label, customId, style = ButtonStyle.Primary, url, emoji, disabled = false }) {
  const b = { type: ComponentType.Button, label, style: url ? ButtonStyle.Link : style, disabled };
  if (url) b.url = url;
  else b.custom_id = customId;
  if (emoji) b.emoji = typeof emoji === "string" ? { name: emoji } : emoji;
  return b;
}

/** A select menu. `kind` is "string" (default), "user", "role", "mentionable", or "channel". */
export function select({ customId, options = [], placeholder, min = 1, max = 1, kind = "string", disabled = false }) {
  const type = { string: 3, user: 5, role: 6, mentionable: 7, channel: 8 }[kind] ?? 3;
  const s = { type, custom_id: customId, placeholder, min_values: min, max_values: max, disabled };
  if (type === 3)
    s.options = options.map((o) => (typeof o === "string" ? { label: o, value: o } : o));
  return s;
}

/** A text box for a modal. */
export function textInput({ customId, label, style = TextInputStyle.Short, required = true, placeholder, value, minLength, maxLength }) {
  return row({ type: ComponentType.TextInput, custom_id: customId, label, style, required, placeholder, value, min_length: minLength, max_length: maxLength });
}

/** A pop-up form with up to 5 text inputs. */
export const modal = ({ customId, title, inputs }) => ({ custom_id: customId, title, components: inputs.map(toJSON) });

/** A slash command option. */
export function option(type, name, description, extra = {}) {
  return { type, name, description, ...extra };
}

/** Timestamp markdown that shows in each reader's own time zone. Styles: t T d D f F R. */
export const timestamp = (date, style = "f") => `<t:${Math.floor(new Date(date).getTime() / 1000)}:${style}>`;
export const mention = {
  user: (id) => `<@${id}>`,
  role: (id) => `<@&${id}>`,
  channel: (id) => `<#${id}>`,
};
