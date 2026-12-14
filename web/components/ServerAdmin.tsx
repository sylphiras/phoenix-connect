"use client";

import { useCallback, useEffect, useMemo, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { hexColor, uploadMedia } from "@/lib/settings";
import { WebhooksTab } from "./Webhooks";
import { emojiUrl } from "@/lib/customEmoji";
import { ChannelType, displayName, has, Perm, type Channel, type CustomEmoji, type Role, type Server, type User } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { Check, ChevronDown, ChevronUp, Slash, SmilePlus, X } from "lucide-react";

/** Every permission people can set, grouped like the settings screens people know. Keys match locale keys. */
export const PERM_GROUPS: { group: string; perms: [string, number][] }[] = [
  {
    group: "general",
    perms: [
      ["view_channel", 10],
      ["manage_channels", 4],
      ["manage_roles", 28],
      ["manage_expressions", 30],
      ["manage_webhooks", 29],
      ["manage_server", 5],
      ["view_audit_log", 7],
      ["create_invite", 0],
      ["change_nickname", 26],
      ["manage_nicknames", 27],
      ["kick_members", 1],
      ["ban_members", 2],
      ["moderate_members", 40],
      ["create_events", 44],
      ["manage_events", 33],
      ["administrator", 3],
    ],
  },
  {
    group: "text",
    perms: [
      ["send_messages", 11],
      ["send_messages_in_threads", 38],
      ["create_public_threads", 35],
      ["create_private_threads", 36],
      ["embed_links", 14],
      ["attach_files", 15],
      ["add_reactions", 6],
      ["mention_everyone", 17],
      ["manage_messages", 13],
      ["manage_threads", 34],
      ["read_message_history", 16],
      ["use_external_apps", 50],
    ],
  },
  {
    group: "voice",
    perms: [
      ["connect", 20],
      ["speak", 21],
      ["use_soundboard", 42],
      ["mute_members", 22],
      ["move_members", 24],
    ],
  },
];

/** Server-wide permissions that make no sense on a single channel. */
const SERVER_ONLY = new Set([28, 5, 7, 26, 27, 1, 2, 40, 3, 44, 33]);

const bit = (n: number) => 1n << BigInt(n);
const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

/* ---------- Roles ---------- */

export function RolesTab({ server }: { server: Server }) {
  const { t } = useT();
  const { dispatch } = useApp();
  const roles = useMemo(() => [...server.roles].sort((a, b) => b.position - a.position), [server.roles]);
  const [selected, setSelected] = useState<string | null>(roles.find((r) => r.id !== server.id)?.id ?? server.id);
  const [error, setError] = useState("");
  const role = roles.find((r) => r.id === selected) ?? roles[0];

  const create = async () => {
    setError("");
    try {
      const r = await api<Role>("POST", `/servers/${server.id}/roles`, { name: t("common.roles.new_role"), permissions: "0" });
      // Show it right away instead of waiting for the live update.
      dispatch({ type: "dispatch", t: "ROLE_CREATE", d: r });
      setSelected(r.id);
    } catch (e) {
      setError(errText(e));
    }
  };
  const move = async (r: Role, dir: 1 | -1) => {
    const others = roles.filter((x) => x.id !== server.id);
    const i = others.findIndex((x) => x.id === r.id);
    const swap = others[i - dir];
    if (!swap) return;
    try {
      await api("PATCH", `/servers/${server.id}/roles/${r.id}`, { position: swap.position });
      await api("PATCH", `/servers/${server.id}/roles/${swap.id}`, { position: r.position });
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className="roles-editor">
      <div className="roles-list">
        <button className="primary" onClick={create}>
          ＋ {t("common.roles.create")}
        </button>
        <ul>
          {roles.map((r) => (
            <li key={r.id}>
              <button className={r.id === role?.id ? "active" : ""} onClick={() => setSelected(r.id)}>
                <span className="role-dot" style={{ background: hexColor(r.color || null) ?? "var(--faint)" }} />
                <span className="truncate">{r.id === server.id ? "@everyone" : r.name}</span>
              </button>
              {r.id !== server.id && (
                <span className="role-move">
                  <button className="icon-button" onClick={() => move(r, 1)} aria-label={t("common.roles.move_up")} title={t("common.roles.move_up")}>
                    <ChevronUp />
                  </button>
                  <button className="icon-button" onClick={() => move(r, -1)} aria-label={t("common.roles.move_down")} title={t("common.roles.move_down")}>
                    <ChevronDown />
                  </button>
                </span>
              )}
            </li>
          ))}
        </ul>
        <p className="muted small">{t("common.roles.order_hint")}</p>
      </div>
      {role && <RoleEditor key={role.id} server={server} role={role} onDeleted={() => setSelected(server.id)} />}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

function RoleEditor({ server, role, onDeleted }: { server: Server; role: Role; onDeleted: () => void }) {
  const { t } = useT();
  const everyone = role.id === server.id;
  const [name, setName] = useState(role.name);
  const [color, setColor] = useState(role.color);
  const [hoist, setHoist] = useState(role.hoist);
  const [mentionable, setMentionable] = useState(role.mentionable);
  const [perms, setPerms] = useState(BigInt(role.permissions));
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const [filter, setFilter] = useState("");
  const changed = name !== role.name || color !== role.color || hoist !== role.hoist || mentionable !== role.mentionable || perms !== BigInt(role.permissions);

  const save = async () => {
    setError("");
    try {
      await api("PATCH", `/servers/${server.id}/roles/${role.id}`, {
        ...(everyone ? {} : { name, color, hoist, mentionable }),
        permissions: perms.toString(),
      });
      setSaved(true);
      setTimeout(() => setSaved(false), 1500);
    } catch (e) {
      setError(errText(e));
    }
  };
  const remove = async () => {
    if (!confirm(t("common.roles.delete_confirm", { name: role.name }))) return;
    try {
      await api("DELETE", `/servers/${server.id}/roles/${role.id}`);
      onDeleted();
    } catch (e) {
      setError(errText(e));
    }
  };
  const reset = () => {
    setName(role.name);
    setColor(role.color);
    setHoist(role.hoist);
    setMentionable(role.mentionable);
    setPerms(BigInt(role.permissions));
  };

  return (
    <div className="role-editor stack">
      <h3>{t("common.roles.edit", { name: everyone ? "@everyone" : role.name })}</h3>
      {everyone && <p className="muted small">{t("common.roles.everyone_hint")}</p>}
      {!everyone && (
        <>
          <label>
            {t("common.roles.name")}
            <input value={name} maxLength={100} onChange={(e) => setName(e.target.value)} />
          </label>
          <div className="stack tight">
            <span className="label-text">{t("common.roles.color")}</span>
            <div className="row wrap role-colors">
              {[0, 0xff6a00, 0xe0457b, 0x7c5cff, 0x3b82f6, 0x2bb3a3, 0x3ccf8e, 0xf0b232, 0xf2545b, 0x95a5a6].map((c) => (
                <button
                  key={c}
                  className={`swatch ${color === c ? "active" : ""}`}
                  style={{ background: c ? hexColor(c) : "var(--faint)" }}
                  aria-label={c ? hexColor(c) : t("common.roles.no_color")}
                  aria-pressed={color === c}
                  onClick={() => setColor(c)}
                />
              ))}
              <input type="color" className="color-input" value={hexColor(color || 0x99aab5)} onChange={(e) => setColor(parseInt(e.target.value.slice(1), 16))} aria-label={t("common.roles.custom_color")} />
            </div>
          </div>
          <label className="switch-row">
            <span>
              <span className="switch-label">{t("common.roles.hoist")}</span>
            </span>
            <input type="checkbox" role="switch" className="switch" checked={hoist} onChange={(e) => setHoist(e.target.checked)} />
          </label>
          <label className="switch-row">
            <span>
              <span className="switch-label">{t("common.roles.mentionable")}</span>
            </span>
            <input type="checkbox" role="switch" className="switch" checked={mentionable} onChange={(e) => setMentionable(e.target.checked)} />
          </label>
        </>
      )}
      <input type="search" placeholder={t("common.roles.search_perms")} value={filter} onChange={(e) => setFilter(e.target.value)} aria-label={t("common.roles.search_perms")} />
      {PERM_GROUPS.map((g) => {
        const list = g.perms.filter(([k]) => !filter || t(`common.perms.${k}`).toLowerCase().includes(filter.toLowerCase()));
        if (!list.length) return null;
        return (
          <section key={g.group} className="perm-group">
            <h3>{t(`common.perms.group_${g.group}`)}</h3>
            {list.map(([k, n]) => (
              <label key={k} className="switch-row">
                <span>
                  <span className="switch-label">{t(`common.perms.${k}`)}</span>
                  <span className="switch-hint">{t(`common.perms.${k}_hint`)}</span>
                </span>
                <input
                  type="checkbox"
                  role="switch"
                  className="switch"
                  checked={(perms & bit(n)) !== 0n}
                  onChange={(e) => setPerms(e.target.checked ? perms | bit(n) : perms & ~bit(n))}
                />
              </label>
            ))}
          </section>
        );
      })}
      {!everyone && (
        <div>
          <button className="danger" onClick={remove}>
            {t("common.roles.delete")}
          </button>
        </div>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {(changed || saved) && (
        <div className="unsaved-bar inline" role="status">
          <span>{saved ? t("common.settings.saved") : t("common.usettings.unsaved")}</span>
          {!saved && (
            <div className="row">
              <button className="link" onClick={reset}>
                {t("common.usettings.reset")}
              </button>
              <button className="success" onClick={save}>
                {t("common.usettings.save_changes")}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/* ---------- Invites ---------- */

interface Invite {
  code: string;
  channel?: { id: string; name: string | null } | null;
  inviter?: User | null;
  uses: number;
  max_uses: number | null;
  expires_at: string | null;
  created_at: string;
}

export function InvitesTab({ server }: { server: Server }) {
  const { t } = useT();
  const [list, setList] = useState<Invite[] | null>(null);
  const [error, setError] = useState("");
  const load = () =>
    api<Invite[]>("GET", `/servers/${server.id}/invites`)
      .then(setList)
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);
  const revoke = async (code: string) => {
    try {
      await api("DELETE", `/invites/${code}`);
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <p className="muted small">{t("common.invites.hint")}</p>
      {error && <p className="error">{error}</p>}
      {list?.length === 0 && <p className="muted">{t("common.invites.none")}</p>}
      {!!list?.length && (
        <table className="invite-table">
          <thead>
            <tr>
              <th>{t("common.invites.code")}</th>
              <th>{t("common.invites.channel")}</th>
              <th>{t("common.invites.uses")}</th>
              <th>{t("common.invites.expires")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {list.map((i) => (
              <tr key={i.code}>
                <td>
                  <code>{i.code}</code>
                  {i.inviter && <div className="muted small">{displayName(i.inviter)}</div>}
                </td>
                <td>#{i.channel?.name ?? "?"}</td>
                <td>
                  {i.uses}
                  {i.max_uses ? ` / ${i.max_uses}` : ""}
                </td>
                <td>{i.expires_at ? new Date(i.expires_at).toLocaleString() : t("common.invites.never")}</td>
                <td>
                  <button className="danger" onClick={() => revoke(i.code)}>
                    {t("common.invites.revoke")}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

/* ---------- Channel settings ---------- */

export function ChannelSettings({ server, channel, onClose }: { server: Server; channel: Channel; onClose: () => void }) {
  const { t } = useT();
  const { setView } = useApp();
  const [tab, setTab] = useState<"overview" | "permissions" | "integrations">("overview");
  const canHooks = has(server.permissions, Perm.MANAGE_WEBHOOKS) && (channel.type === ChannelType.TEXT || channel.type === ChannelType.ANNOUNCEMENT);
  const [name, setName] = useState(channel.name ?? "");
  const [topic, setTopic] = useState(channel.topic ?? "");
  const [slow, setSlow] = useState(channel.slowmode_seconds);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const isCategory = channel.type === ChannelType.CATEGORY;
  const voice = channel.type === ChannelType.VOICE || channel.type === ChannelType.STAGE;

  const save = async () => {
    setError("");
    try {
      await api("PATCH", `/channels/${channel.id}`, { name, ...(isCategory || voice ? {} : { topic, slowmode_seconds: slow }) });
      setSaved(true);
      setTimeout(() => setSaved(false), 1500);
    } catch (e) {
      setError(errText(e));
    }
  };
  const remove = async () => {
    if (!confirm(t("common.channel.delete_confirm", { name: channel.name ?? "" }))) return;
    try {
      await api("DELETE", `/channels/${channel.id}`);
      setView({ kind: "server", serverId: server.id });
      onClose();
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <Modal title={t(isCategory ? "common.channel.category_settings" : "common.channel.settings", { name: channel.name ?? "" })} onClose={onClose}>
      <div className="settings-modal">
        <nav className="tabs" role="tablist">
          {(canHooks ? (["overview", "permissions", "integrations"] as const) : (["overview", "permissions"] as const)).map((x) => (
            <button key={x} role="tab" aria-selected={tab === x} className={tab === x ? "active" : ""} onClick={() => setTab(x)}>
              {t(`common.channel.tab_${x}`)}
            </button>
          ))}
        </nav>
        <div className="settings-pane stack">
          {tab === "overview" && (
            <>
              <label>
                {t("common.channel.name")}
                <input value={name} maxLength={100} onChange={(e) => setName(e.target.value)} />
              </label>
              {!isCategory && !voice && (
                <>
                  <label>
                    {t("common.channel.topic")}
                    <textarea rows={3} maxLength={1024} value={topic} onChange={(e) => setTopic(e.target.value)} />
                  </label>
                  <label>
                    {t("common.channel.slowmode")}
                    <select value={slow} onChange={(e) => setSlow(Number(e.target.value))}>
                      {[0, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 21600].map((s) => (
                        <option key={s} value={s}>
                          {s === 0 ? t("common.channel.slowmode_off") : s < 60 ? `${s}s` : s < 3600 ? `${s / 60}m` : `${s / 3600}h`}
                        </option>
                      ))}
                    </select>
                  </label>
                </>
              )}
              <div className="row">
                <button className="primary" onClick={save}>
                  {saved ? t("common.settings.saved") : t("common.usettings.save_changes")}
                </button>
                <span className="grow" />
                <button className="danger" onClick={remove}>
                  {t(isCategory ? "common.channel.delete_category" : "common.channel.delete")}
                </button>
              </div>
            </>
          )}
          {tab === "permissions" && <ChannelPermissions server={server} channel={channel} />}
          {tab === "integrations" && <WebhooksTab server={server} channel={channel} />}
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}
        </div>
      </div>
    </Modal>
  );
}

function ChannelPermissions({ server, channel }: { server: Server; channel: Channel }) {
  const { t } = useT();
  const { state } = useApp();
  const overwrites = channel.permission_overwrites ?? [];
  const [target, setTarget] = useState<string>(overwrites[0]?.id ?? server.id);
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState("");
  const members = state.members[server.id] ?? [];
  const current = overwrites.find((o) => o.id === target);
  const [allow, setAllow] = useState(BigInt(current?.allow ?? "0"));
  const [deny, setDeny] = useState(BigInt(current?.deny ?? "0"));
  useEffect(() => {
    const o = (channel.permission_overwrites ?? []).find((x) => x.id === target);
    setAllow(BigInt(o?.allow ?? "0"));
    setDeny(BigInt(o?.deny ?? "0"));
  }, [target, channel.permission_overwrites]);
  const isRole = (id: string) => server.roles.some((r) => r.id === id);
  const label = (id: string) => {
    if (id === server.id) return "@everyone";
    const r = server.roles.find((x) => x.id === id);
    if (r) return r.name;
    const m = members.find((x) => x.user.id === id);
    return m ? m.nickname || displayName(m.user) : id;
  };
  const targets = [...new Set([server.id, ...overwrites.map((o) => o.id), ...(target ? [target] : [])])];
  const save = async () => {
    setError("");
    try {
      if (allow === 0n && deny === 0n && target !== server.id) await api("DELETE", `/channels/${channel.id}/permissions/${target}`);
      else await api("PUT", `/channels/${channel.id}/permissions/${target}`, { type: isRole(target) ? 0 : 1, allow: allow.toString(), deny: deny.toString() });
    } catch (e) {
      setError(errText(e));
    }
  };
  const set = (n: number, v: "allow" | "neutral" | "deny") => {
    const b = bit(n);
    setAllow(v === "allow" ? allow | b : allow & ~b);
    setDeny(v === "deny" ? deny | b : deny & ~b);
  };
  const changed = allow !== BigInt(current?.allow ?? "0") || deny !== BigInt(current?.deny ?? "0");
  const canAdmin = has(server.permissions, Perm.MANAGE_ROLES);

  return (
    <div className="channel-perms">
      <p className="muted small">{t("common.channel.perms_hint")}</p>
      <div className="perm-targets">
        <ul>
          {targets.map((id) => (
            <li key={id}>
              <button className={id === target ? "active" : ""} onClick={() => setTarget(id)}>
                {isRole(id) ? <span className="role-dot" style={{ background: hexColor(server.roles.find((r) => r.id === id)?.color || null) ?? "var(--faint)" }} /> : <Avatar user={members.find((m) => m.user.id === id)?.user} size={20} />}
                <span className="truncate">{label(id)}</span>
              </button>
            </li>
          ))}
        </ul>
        {canAdmin &&
          (adding ? (
            <select
              autoFocus
              defaultValue=""
              onChange={(e) => {
                if (e.target.value) setTarget(e.target.value);
                setAdding(false);
              }}
              onBlur={() => setAdding(false)}
              aria-label={t("common.channel.add_target")}
            >
              <option value="">{t("common.channel.add_target")}</option>
              <optgroup label={t("common.channel.roles")}>
                {server.roles
                  .filter((r) => !targets.includes(r.id))
                  .map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.name}
                    </option>
                  ))}
              </optgroup>
              <optgroup label={t("common.channel.members")}>
                {members
                  .filter((m) => !targets.includes(m.user.id))
                  .slice(0, 200)
                  .map((m) => (
                    <option key={m.user.id} value={m.user.id}>
                      {m.nickname || displayName(m.user)}
                    </option>
                  ))}
              </optgroup>
            </select>
          ) : (
            <button onClick={() => setAdding(true)}>＋ {t("common.channel.add_target")}</button>
          ))}
      </div>
      <div className="perm-grid">
        {PERM_GROUPS.map((g) => (
          <section key={g.group} className="perm-group">
            <h3>{t(`common.perms.group_${g.group}`)}</h3>
            {g.perms
              .filter(([, n]) => !SERVER_ONLY.has(n))
              .map(([k, n]) => {
                const v = (allow & bit(n)) !== 0n ? "allow" : (deny & bit(n)) !== 0n ? "deny" : "neutral";
                return (
                  <div key={k} className="tri-row">
                    <span>{t(`common.perms.${k}`)}</span>
                    <span className="tri" role="radiogroup" aria-label={t(`common.perms.${k}`)}>
                      {(["deny", "neutral", "allow"] as const).map((x) => (
                        <button key={x} role="radio" aria-checked={v === x} className={`tri-${x} ${v === x ? "active" : ""}`} onClick={() => set(n, x)} title={t(`common.channel.${x}`)} aria-label={t(`common.channel.${x}`)}>
                          {x === "deny" ? <X /> : x === "allow" ? <Check /> : <Slash />}
                        </button>
                      ))}
                    </span>
                  </div>
                );
              })}
          </section>
        ))}
      </div>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {changed && (
        <div className="unsaved-bar inline" role="status">
          <span>{t("common.usettings.unsaved")}</span>
          <div className="row">
            <button
              className="link"
              onClick={() => {
                setAllow(BigInt(current?.allow ?? "0"));
                setDeny(BigInt(current?.deny ?? "0"));
              }}
            >
              {t("common.usettings.reset")}
            </button>
            <button className="success" onClick={save}>
              {t("common.usettings.save_changes")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/** Server settings: Emoji tab: upload, rename, and remove custom emoji. */
export function EmojiTab({ server }: { server: Server }) {
  const { t } = useT();
  const { dispatch } = useApp();
  const emojis = server.emojis ?? [];
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = useCallback(
    () =>
      api<CustomEmoji[]>("GET", `/servers/${server.id}/emojis`)
        .then((list) => dispatch({ type: "dispatch", t: "SERVER_EMOJIS_UPDATE", d: { server_id: server.id, emojis: list } }))
        .catch(() => {}),
    [server.id, dispatch],
  );
  const upload = async (files: FileList | null) => {
    if (!files?.length) return;
    setError("");
    setBusy(true);
    for (const f of Array.from(files).slice(0, 20)) {
      try {
        if (f.size > 512 * 1024) throw new Error(t("common.emoji_admin.too_big", { name: f.name }));
        const url = await uploadMedia(f);
        const name = f.name.replace(/\.[^.]+$/, "").replace(/[^\w]+/g, "_").slice(0, 32).padEnd(2, "_");
        await api("POST", `/servers/${server.id}/emojis`, { name, url });
      } catch (e) {
        setError(e instanceof ApiError || e instanceof Error ? e.message : String(e));
      }
    }
    setBusy(false);
    refresh();
  };
  return (
    <div className="stack emoji-admin">
      <p className="muted small">{t("common.emoji_admin.hint", { max: 250 })}</p>
      <div className="row">
        <label className="button-like primary">
          {busy ? t("common.usettings.uploading") : t("common.emoji_admin.upload")}
          <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" multiple hidden disabled={busy} onChange={(e) => { upload(e.target.files); e.target.value = ""; }} />
        </label>
        <span className="muted small">{t("common.emoji_admin.count", { count: emojis.length, max: 250 })}</span>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {emojis.length === 0 ? (
        <div className="empty-state">
          <SmilePlus aria-hidden="true" />
          <p>{t("common.emoji_admin.none")}</p>
        </div>
      ) : (
        <table className="emoji-table">
          <thead>
            <tr>
              <th>{t("common.emoji_admin.image")}</th>
              <th>{t("common.emoji_admin.name")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {emojis.map((e) => (
              <EmojiRow key={e.id} server={server} emoji={e} onError={setError} />
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function EmojiRow({ server, emoji, onError }: { server: Server; emoji: CustomEmoji; onError: (e: string) => void }) {
  const { t } = useT();
  const [name, setName] = useState(emoji.name);
  useEffect(() => setName(emoji.name), [emoji.name]);
  const rename = () => {
    if (name === emoji.name) return;
    api("PATCH", `/servers/${server.id}/emojis/${emoji.id}`, { name }).catch((e) => {
      onError(e instanceof ApiError ? e.message : String(e));
      setName(emoji.name);
    });
  };
  return (
    <tr>
      <td>
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={emojiUrl(emoji.id)} alt="" className="custom-emoji emoji-admin-img" />
      </td>
      <td>
        <input value={name} maxLength={32} onChange={(e) => setName(e.target.value)} onBlur={rename} onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()} aria-label={t("common.emoji_admin.name")} />
      </td>
      <td>
        <button className="icon-button danger" onClick={() => api("DELETE", `/servers/${server.id}/emojis/${emoji.id}`).catch(() => {})} aria-label={t("common.emoji_admin.delete", { name: emoji.name })} title={t("common.emoji_admin.delete", { name: emoji.name })}>
          <X />
        </button>
      </td>
    </tr>
  );
}
