"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import {
  ChannelType,
  ComponentType,
  displayName,
  MessageFlags,
  OptionType,
  type ActionRow,
  type AppInfo,
  type ApplicationCommand,
  type Channel,
  type CommandOption,
  type ComponentEmoji,
  type Message,
  type MessageComponent,
  type Server,
} from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { emojiUrl } from "@/lib/customEmoji";
import { Blocks, CornerDownRight, ExternalLink, EyeOff, LoaderCircle, SquareSlash, X } from "lucide-react";

const newNonce = () => `${Date.now()}${Math.random().toString().slice(2, 8)}`;

type GatewayEvent = { t: string; d: any };

/** Wait for one gateway event that matches. */
function waitFor(match: (e: GatewayEvent) => boolean, ms: number): { promise: Promise<GatewayEvent>; cancel: () => void } {
  let cancel = () => {};
  const promise = new Promise<GatewayEvent>((resolve, reject) => {
    const on = (ev: Event) => {
      const e = (ev as CustomEvent<GatewayEvent>).detail;
      if (match(e)) {
        cleanup();
        resolve(e);
      }
    };
    const timer = setTimeout(() => {
      cleanup();
      reject(new Error("timeout"));
    }, ms);
    const cleanup = () => {
      clearTimeout(timer);
      window.removeEventListener("phoenix:event", on);
    };
    cancel = cleanup;
    window.addEventListener("phoenix:event", on);
  });
  return { promise, cancel };
}

/** Send an interaction and wait until the app answers (or fails to). Throws a readable message. */
export async function runInteraction(body: Record<string, unknown>): Promise<void> {
  const nonce = newNonce();
  const wait = waitFor((e) => (e.t === "INTERACTION_SUCCESS" || e.t === "INTERACTION_FAILURE") && e.d?.nonce === nonce, 15_000);
  try {
    await api("POST", "/interactions", { ...body, nonce });
  } catch (e) {
    wait.cancel();
    throw new Error(e instanceof ApiError ? e.message : String(e));
  }
  const ev = await wait.promise.catch(() => null);
  if (!ev) throw new Error("The app didn't respond.");
  if (ev.t === "INTERACTION_FAILURE") throw new Error(ev.d.message || "This interaction failed.");
}

/** Ask the app for autocomplete choices for the focused option. */
async function autocomplete(body: Record<string, unknown>): Promise<{ name: string; value: string | number }[]> {
  const nonce = newNonce();
  const wait = waitFor((e) => e.t === "APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE" && e.d?.nonce === nonce, 4000);
  try {
    await api("POST", "/interactions", { ...body, type: 4, nonce });
    return (await wait.promise).d.choices ?? [];
  } catch {
    wait.cancel();
    return [];
  }
}

// ---------- Commands available in a channel ----------

export interface CommandList {
  applications: AppInfo[];
  application_commands: ApplicationCommand[];
}

const cache = new Map<string, Promise<CommandList>>();

/** Slash, user, and message commands of the apps in this channel. Refreshes when apps change. */
export function useAppCommands(channel: Channel | null): CommandList {
  const [list, setList] = useState<CommandList>({ applications: [], application_commands: [] });
  const [version, setVersion] = useState(0);
  useEffect(() => {
    if (!channel) return;
    let live = true;
    const key = channel.id;
    if (!cache.has(key)) cache.set(key, api<CommandList>("GET", `/channels/${key}/application-commands`).catch(() => ({ applications: [], application_commands: [] })));
    cache.get(key)!.then((l) => live && setList(l));
    return () => {
      live = false;
    };
  }, [channel, version]);
  useEffect(() => {
    const on = (ev: Event) => {
      const e = (ev as CustomEvent<GatewayEvent>).detail;
      if (e.t === "APPLICATION_COMMAND_PERMISSIONS_UPDATE" || (e.t === "MEMBER_ADD" && e.d?.user?.bot) || (e.t === "MEMBER_REMOVE" && channel)) {
        cache.clear();
        setVersion((v) => v + 1);
      }
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [channel]);
  return list;
}

/** One entry in the "/" menu: a command, or one of its subcommands. */
export interface SlashEntry {
  key: string;
  /** "/name sub". */
  label: string;
  description: string;
  command: ApplicationCommand;
  /** Subcommand group and subcommand names, if any. */
  path: string[];
  options: CommandOption[];
  app?: AppInfo;
}

export function slashEntries(list: CommandList): SlashEntry[] {
  const out: SlashEntry[] = [];
  for (const c of list.application_commands) {
    if (c.type !== 1) continue;
    const app = list.applications.find((a) => a.id === c.application_id);
    const subs = c.options?.filter((o) => o.type === OptionType.SUB_COMMAND || o.type === OptionType.SUB_COMMAND_GROUP) ?? [];
    if (!subs.length) {
      out.push({ key: c.id, label: `/${c.name}`, description: c.description, command: c, path: [], options: c.options ?? [], app });
      continue;
    }
    for (const s of subs) {
      if (s.type === OptionType.SUB_COMMAND) {
        out.push({ key: `${c.id}:${s.name}`, label: `/${c.name} ${s.name}`, description: s.description, command: c, path: [s.name], options: s.options ?? [], app });
      } else {
        for (const sub of s.options ?? []) {
          out.push({ key: `${c.id}:${s.name}:${sub.name}`, label: `/${c.name} ${s.name} ${sub.name}`, description: sub.description, command: c, path: [s.name, sub.name], options: sub.options ?? [], app });
        }
      }
    }
  }
  return out;
}

export function AppIcon({ app, size = 18 }: { app?: AppInfo | null; size?: number }) {
  if (app?.bot) return <Avatar user={app.bot} size={size} />;
  return <SquareSlash width={size} height={size} />;
}

// ---------- The command form in the composer ----------

type Values = Record<string, string>;

function wrapOptions(entry: SlashEntry, opts: { name: string; type: number; value?: unknown; focused?: boolean }[]) {
  let out: unknown[] = opts;
  const path = [...entry.path];
  if (path.length === 2) out = [{ type: OptionType.SUB_COMMAND_GROUP, name: path[0], options: [{ type: OptionType.SUB_COMMAND, name: path[1], options: out }] }];
  else if (path.length === 1) out = [{ type: OptionType.SUB_COMMAND, name: path[0], options: out }];
  return out;
}

function toValue(o: CommandOption, raw: string): unknown {
  switch (o.type) {
    case OptionType.INTEGER:
      return parseInt(raw, 10);
    case OptionType.NUMBER:
      return parseFloat(raw);
    case OptionType.BOOLEAN:
      return raw === "true";
    default:
      return raw;
  }
}

/** Fills in a slash command's options and runs it. Shown in place of the message box. */
export function CommandForm({ entry, channel, server, onDone, onCancel }: { entry: SlashEntry; channel: Channel; server: Server | null; onDone: () => void; onCancel: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const [values, setValues] = useState<Values>({});
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [suggest, setSuggest] = useState<Record<string, { name: string; value: string | number }[]>>({});
  const timers = useRef<Record<string, ReturnType<typeof setTimeout>>>({});
  const first = useRef<HTMLElement | null>(null);
  useEffect(() => first.current?.focus(), [entry.key]);

  const members = server ? (state.members[server.id] ?? []) : [];
  const people = server ? members.map((m) => m.user) : (state.dms[channel.id]?.recipients ?? []);
  const roles = server ? server.roles.filter((r) => r.id !== server.id) : [];
  const channels = server ? server.channels.filter((c) => c.type !== ChannelType.CATEGORY) : [];

  const filled = () =>
    entry.options
      .filter((o) => values[o.name] !== undefined && values[o.name] !== "")
      .map((o) => ({ type: o.type, name: o.name, value: toValue(o, values[o.name]) }));

  const set = (o: CommandOption, v: string) => {
    setValues((cur) => ({ ...cur, [o.name]: v }));
    if (o.autocomplete) {
      clearTimeout(timers.current[o.name]);
      timers.current[o.name] = setTimeout(async () => {
        const others = filled().filter((x) => x.name !== o.name);
        const choices = await autocomplete({
          channel_id: channel.id,
          data: { id: entry.command.id, name: entry.command.name, type: 1, options: wrapOptions(entry, [...others, { type: o.type, name: o.name, value: v, focused: true }]) },
        });
        setSuggest((cur) => ({ ...cur, [o.name]: choices }));
      }, 250);
    }
  };

  const run = async () => {
    setError("");
    const missing = entry.options.find((o) => o.required && !values[o.name]);
    if (missing) return setError(t("common.apps.fill_in", { name: missing.name }));
    setBusy(true);
    try {
      await runInteraction({ type: 2, channel_id: channel.id, data: { id: entry.command.id, name: entry.command.name, type: 1, options: wrapOptions(entry, filled()) } });
      onDone();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const keys = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey && !(e.target instanceof HTMLSelectElement)) {
      e.preventDefault();
      run();
    }
    if (e.key === "Escape") onCancel();
  };

  const field = (o: CommandOption, i: number) => {
    const ref = (el: HTMLElement | null) => {
      if (i === 0) first.current = el;
    };
    const v = values[o.name] ?? "";
    const pick = (items: { id: string; label: string }[]) => (
      <select ref={ref} value={v} onChange={(e) => set(o, e.target.value)}>
        <option value="">{t("common.apps.choose")}</option>
        {items.map((x) => (
          <option key={x.id} value={x.id}>
            {x.label}
          </option>
        ))}
      </select>
    );
    if (o.choices?.length)
      return pick(o.choices.map((c) => ({ id: String(c.value), label: c.name })));
    switch (o.type) {
      case OptionType.BOOLEAN:
        return pick([
          { id: "true", label: t("common.apps.yes") },
          { id: "false", label: t("common.apps.no") },
        ]);
      case OptionType.USER:
        return pick(people.map((u) => ({ id: u.id, label: `${displayName(u)} (@${u.username})` })));
      case OptionType.ROLE:
        return pick(roles.map((r) => ({ id: r.id, label: `@${r.name}` })));
      case OptionType.CHANNEL:
        return pick(channels.filter((c) => !o.channel_types?.length || o.channel_types.includes(c.type)).map((c) => ({ id: c.id, label: `#${c.name}` })));
      case OptionType.MENTIONABLE:
        return pick([...people.map((u) => ({ id: u.id, label: `@${u.username}` })), ...roles.map((r) => ({ id: r.id, label: `@${r.name}` }))]);
      case OptionType.ATTACHMENT:
        return <span className="muted small">{t("common.apps.no_files")}</span>;
      default: {
        const list = suggest[o.name];
        return (
          <>
            <input
              ref={ref}
              type={o.type === OptionType.INTEGER || o.type === OptionType.NUMBER ? "number" : "text"}
              step={o.type === OptionType.INTEGER ? 1 : "any"}
              min={o.min_value}
              max={o.max_value}
              minLength={o.min_length}
              maxLength={o.max_length ?? 6000}
              value={v}
              list={o.autocomplete ? `ac-${entry.key}-${o.name}` : undefined}
              onChange={(e) => set(o, e.target.value)}
              placeholder={o.description}
            />
            {o.autocomplete && (
              <datalist id={`ac-${entry.key}-${o.name}`}>
                {list?.map((c) => (
                  <option key={String(c.value)} value={String(c.value)}>
                    {c.name}
                  </option>
                ))}
              </datalist>
            )}
          </>
        );
      }
    }
  };

  return (
    <div className="command-form" onKeyDown={keys}>
      <div className="command-form-head">
        <AppIcon app={entry.app} />
        <strong>{entry.label}</strong>
        <span className="muted small truncate">{entry.description}</span>
        {entry.app && <span className="muted small">· {entry.app.name}</span>}
        <button className="icon-button" onClick={onCancel} aria-label={t("common.chat.cancel")} title={t("common.chat.cancel")}>
          <X />
        </button>
      </div>
      {entry.options.length > 0 && (
        <div className="command-fields">
          {entry.options.map((o, i) => (
            <label key={o.name} className="command-field">
              <span>
                {o.name}
                {o.required && <span className="required" aria-label={t("common.apps.required")}> *</span>}
                <small className="muted"> {o.description}</small>
              </span>
              {field(o, i)}
            </label>
          ))}
        </div>
      )}
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      <div className="row command-form-actions">
        <span className="muted small">{t("common.apps.enter_to_run")}</span>
        <button className="primary" onClick={run} disabled={busy} ref={entry.options.length ? undefined : (el) => void (first.current = el)}>
          {busy ? <LoaderCircle className="spin" /> : t("common.apps.run")}
        </button>
      </div>
    </div>
  );
}

// ---------- On messages ----------

/** "Alice used /ping" above an app's reply. */
export function InteractionRef({ m }: { m: Message }) {
  const { t } = useT();
  const meta = m.interaction_metadata;
  if (!meta || !meta.name) return null;
  return (
    <div className="reply-ref interaction-ref muted truncate">
      <CornerDownRight aria-hidden="true" /> {meta.user && <Avatar user={meta.user} size={16} />}{" "}
      {t("common.apps.used", { user: displayName(meta.user), command: meta.name })}
    </div>
  );
}

/** "Only you can see this · Dismiss message" under ephemeral replies. */
export function EphemeralNote({ m }: { m: Message }) {
  const { t } = useT();
  if (!((m.flags ?? 0) & MessageFlags.EPHEMERAL)) return null;
  return (
    <p className="ephemeral-note muted small">
      <EyeOff aria-hidden="true" /> {t("common.apps.only_you")} ·{" "}
      <button className="link" onClick={() => api("DELETE", `/channels/${m.channel_id}/ephemeral/${m.id}`).catch(() => {})}>
        {t("common.apps.dismiss")}
      </button>
    </p>
  );
}

/** "<App> is thinking..." while a deferred reply is pending. */
export function Thinking({ m }: { m: Message }) {
  const { t } = useT();
  if (!((m.flags ?? 0) & MessageFlags.LOADING)) return null;
  return (
    <p className="thinking muted">
      {t("common.apps.thinking", { name: displayName(m.author) })}
      <span className="dots" aria-hidden="true">
        <i />
        <i />
        <i />
      </span>
    </p>
  );
}

function EmojiView({ e }: { e?: ComponentEmoji }) {
  if (!e) return null;
  if (e.id) return <img className="component-emoji" src={emojiUrl(e.id)} alt={`:${e.name ?? ""}:`} />;
  return <span className="component-emoji">{e.name}</span>;
}

const STYLE = ["", "primary", "secondary", "success", "danger", "link"];

/** Buttons and select menus an app put on a message. */
export function MessageComponents({ m, server }: { m: Message; server: Server | null }) {
  const { t } = useT();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  if (!m.components?.length) return null;
  const fire = async (c: MessageComponent, values?: string[]) => {
    if (!c.custom_id || busy) return;
    setError("");
    setBusy(c.custom_id);
    try {
      await runInteraction({ type: 3, channel_id: m.channel_id, message_id: m.id, data: { custom_id: c.custom_id, component_type: c.type, values } });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };
  const disabled = !!m.pending || !!((m.flags ?? 0) & MessageFlags.LOADING);
  return (
    <div className="app-components">
      {m.components.map((row: ActionRow, i) => (
        <div className="component-row" key={i}>
          {row.components.map((c, j) =>
            c.type === ComponentType.BUTTON ? (
              c.style === 5 ? (
                <a key={j} className="app-button link" href={c.url} target="_blank" rel="noopener noreferrer nofollow" aria-disabled={c.disabled}>
                  <EmojiView e={c.emoji} />
                  {c.label}
                  <ExternalLink aria-hidden="true" />
                </a>
              ) : (
                <button key={j} className={`app-button ${STYLE[c.style ?? 2] ?? "secondary"}`} disabled={c.disabled || disabled || busy !== null} onClick={() => fire(c)}>
                  {busy === c.custom_id ? <LoaderCircle className="spin" /> : <EmojiView e={c.emoji} />}
                  {c.label}
                </button>
              )
            ) : (
              <SelectMenu key={j} c={c} server={server} channelId={m.channel_id} disabled={c.disabled || disabled || busy !== null} onPick={(v) => fire(c, v)} />
            ),
          )}
        </div>
      ))}
      {error && (
        <p className="error small" role="alert">
          {error || t("common.apps.failed")}
        </p>
      )}
    </div>
  );
}

function SelectMenu({ c, server, channelId, disabled, onPick }: { c: MessageComponent; server: Server | null; channelId: string; disabled: boolean; onPick: (values: string[]) => void }) {
  const { t } = useT();
  const { state } = useApp();
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const ref = useRef<HTMLDivElement>(null);
  const items = useMemo((): { value: string; label: string; description?: string; emoji?: ComponentEmoji }[] => {
    const people = server ? (state.members[server.id] ?? []).map((m) => m.user) : (state.dms[channelId]?.recipients ?? []);
    const roles = server ? server.roles.filter((r) => r.id !== server.id) : [];
    switch (c.type) {
      case ComponentType.STRING_SELECT:
        return (c.options ?? []).map((o) => ({ value: o.value, label: o.label, description: o.description, emoji: o.emoji }));
      case ComponentType.USER_SELECT:
        return people.map((u) => ({ value: u.id, label: displayName(u), description: `@${u.username}` }));
      case ComponentType.ROLE_SELECT:
        return roles.map((r) => ({ value: r.id, label: `@${r.name}` }));
      case ComponentType.CHANNEL_SELECT:
        return (server?.channels ?? []).filter((x) => x.type !== ChannelType.CATEGORY && (!c.channel_types?.length || c.channel_types.includes(x.type))).map((x) => ({ value: x.id, label: `#${x.name}` }));
      default:
        return [...people.map((u) => ({ value: u.id, label: `@${u.username}` })), ...roles.map((r) => ({ value: r.id, label: `@${r.name}` }))];
    }
  }, [c, server, state.members, state.dms, channelId]);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);
  const max = c.max_values ?? 1;
  const min = c.min_values ?? 1;
  const toggle = (v: string) => {
    if (max === 1) {
      setOpen(false);
      setPicked([v]);
      onPick([v]);
      return;
    }
    setPicked((cur) => (cur.includes(v) ? cur.filter((x) => x !== v) : cur.length < max ? [...cur, v] : cur));
  };
  const shown = picked.map((v) => items.find((i) => i.value === v)?.label ?? v).join(", ");
  return (
    <div className="app-select" ref={ref}>
      <button className="app-select-trigger" disabled={disabled} aria-haspopup="listbox" aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className="truncate">{shown || c.placeholder || t("common.apps.make_selection")}</span>
      </button>
      {open && (
        <div className="app-select-menu" role="listbox" aria-multiselectable={max > 1}>
          {items.map((i) => (
            <button key={i.value} role="option" aria-selected={picked.includes(i.value)} className={picked.includes(i.value) ? "on" : ""} onClick={() => toggle(i.value)}>
              <EmojiView e={i.emoji} />
              <span>
                <span className="truncate">{i.label}</span>
                {i.description && <small className="muted truncate">{i.description}</small>}
              </span>
            </button>
          ))}
          {!items.length && <p className="muted small">{t("common.apps.nothing_to_pick")}</p>}
          {max > 1 && (
            <div className="row app-select-done">
              <button
                className="primary"
                disabled={picked.length < min}
                onClick={() => {
                  setOpen(false);
                  onPick(picked);
                }}
              >
                {t("common.apps.done")}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

// ---------- Context menus: user and message commands ----------

/** Apps menu on a message: message commands, and user commands for its author. */
export function AppsMenuButton({ m, channel }: { m: Message; channel: Channel | null }) {
  const { t } = useT();
  const list = useAppCommands(channel);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);
  const cmds = list.application_commands.filter((c) => c.type === 3 || (c.type === 2 && m.author && !m.webhook_id));
  if (!cmds.length || !channel || (m.flags ?? 0) & MessageFlags.EPHEMERAL) return null;
  const run = async (c: ApplicationCommand) => {
    setOpen(false);
    setError("");
    try {
      await runInteraction({ type: 2, channel_id: channel.id, data: { id: c.id, name: c.name, type: c.type, target_id: c.type === 3 ? m.id : m.author!.id } });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setTimeout(() => setError(""), 5000);
    }
  };
  return (
    <div className="apps-menu-anchor" ref={ref}>
      <button onClick={() => setOpen(!open)} aria-label={t("common.apps.apps")} title={error || t("common.apps.apps")} className={error ? "danger" : ""}>
        <Blocks />
      </button>
      {open && (
        <div className="apps-menu" role="menu">
          {[3, 2].map((type) => {
            const group = cmds.filter((c) => c.type === type);
            if (!group.length) return null;
            return (
              <div key={type}>
                <h4 className="muted small">{t(type === 3 ? "common.apps.message_commands" : "common.apps.user_commands")}</h4>
                {group.map((c) => (
                  <button key={c.id} role="menuitem" onClick={() => run(c)}>
                    <AppIcon app={list.applications.find((a) => a.id === c.application_id)} size={16} /> {c.name}
                  </button>
                ))}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

// ---------- Modals opened by apps ----------

interface ModalRequest {
  id: string;
  channel_id: string;
  application: AppInfo | null;
  custom_id: string;
  title: string;
  components: ActionRow[];
}

/** Shows forms that apps open (mounted once in the app shell). */
export function AppModalHost() {
  const { t } = useT();
  const [modal, setModal] = useState<ModalRequest | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const on = (ev: Event) => {
      const e = (ev as CustomEvent<GatewayEvent>).detail;
      if (e.t !== "INTERACTION_MODAL_CREATE") return;
      const m = e.d as ModalRequest;
      const initial: Record<string, string> = {};
      for (const row of m.components) for (const c of row.components) if (c.custom_id) initial[c.custom_id] = c.value ?? "";
      setValues(initial);
      setError("");
      setModal(m);
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, []);
  const submit = useCallback(async () => {
    if (!modal || !modal.application) return;
    setBusy(true);
    setError("");
    try {
      await runInteraction({
        type: 5,
        application_id: modal.application.id,
        channel_id: modal.channel_id,
        data: {
          custom_id: modal.custom_id,
          components: modal.components.map((row) => ({ type: 1, components: row.components.map((c) => ({ type: 4, custom_id: c.custom_id, value: values[c.custom_id ?? ""] ?? "" })) })),
        },
      });
      setModal(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [modal, values]);
  if (!modal) return null;
  return (
    <Modal title={modal.title} onClose={() => setModal(null)}>
      <form
        className="stack app-modal"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        {modal.application && (
          <p className="muted small row">
            <AppIcon app={modal.application} size={16} /> {modal.application.name}
          </p>
        )}
        {modal.components.map((row) =>
          row.components.map((c) => (
            <label key={c.custom_id} className="field">
              <span>
                {c.label}
                {c.required !== false && <span className="required"> *</span>}
              </span>
              {c.style === 2 ? (
                <textarea
                  value={values[c.custom_id!] ?? ""}
                  required={c.required !== false}
                  minLength={c.min_length}
                  maxLength={c.max_length ?? 4000}
                  placeholder={c.placeholder}
                  onChange={(e) => setValues((v) => ({ ...v, [c.custom_id!]: e.target.value }))}
                />
              ) : (
                <input
                  value={values[c.custom_id!] ?? ""}
                  required={c.required !== false}
                  minLength={c.min_length}
                  maxLength={c.max_length ?? 4000}
                  placeholder={c.placeholder}
                  onChange={(e) => setValues((v) => ({ ...v, [c.custom_id!]: e.target.value }))}
                />
              )}
            </label>
          )),
        )}
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row modal-actions">
          <button type="button" onClick={() => setModal(null)}>
            {t("common.chat.cancel")}
          </button>
          <button className="primary" type="submit" disabled={busy}>
            {t("common.apps.submit")}
          </button>
        </div>
      </form>
    </Modal>
  );
}

// ---------- Server settings: apps added to the server ----------

interface Integration {
  id: string;
  application: AppInfo;
  scopes: string[];
  user: { id: string; username: string; display_name: string | null } | null;
  command_count: number;
  added_at: string;
}

export function AppsTab({ server }: { server: Server }) {
  const { t } = useT();
  const [list, setList] = useState<Integration[] | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(() => {
    api<Integration[]>("GET", `/servers/${server.id}/integrations`)
      .then(setList)
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  }, [server.id]);
  useEffect(load, [load]);
  const remove = async (i: Integration) => {
    if (!confirm(t("common.apps.remove_confirm", { name: i.application.name }))) return;
    try {
      await api("DELETE", `/servers/${server.id}/integrations/${i.id}`);
      load();
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  return (
    <div className="stack">
      <div className="integration-intro">
        <Blocks aria-hidden="true" />
        <div>
          <strong>{t("common.apps.title")}</strong>
          <p className="muted small">{t("common.apps.hint")}</p>
        </div>
        <a className="button primary" href="/apps" target="_blank" rel="noopener">
          {t("common.apps.browse")}
        </a>
        <a className="button" href="/developers" target="_blank" rel="noopener">
          {t("common.apps.build")}
        </a>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {list?.length === 0 && (
        <div className="empty-state">
          <Blocks aria-hidden="true" />
          <p>{t("common.apps.none")}</p>
        </div>
      )}
      <ul className="webhook-list">
        {list?.map((i) => (
          <li key={i.id} className="app-integration">
            <AppIcon app={i.application} size={32} />
            <div>
              <strong>{i.application.name}</strong>
              <p className="muted small">
                {t("common.apps.added_by", { user: i.user ? i.user.display_name || i.user.username : "?" })} · {t("common.apps.command_count", { count: i.command_count })}
              </p>
              {i.application.description && <p className="small">{i.application.description}</p>}
            </div>
            <button className="danger" onClick={() => remove(i)}>
              {t("common.apps.remove")}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
