"use client";

import { FlaresTab, StoreTab } from "./ServerPerks";
import { useCallback, useEffect, useState } from "react";
import { api, ApiError, reasonHeader } from "@/lib/api";
import { useT } from "@/lib/i18n";
import {
  ChannelType,
  displayName,
  has,
  Perm,
  timedOut,
  type AuditEntry,
  type AutoModRule,
  type Member,
  type Message,
  type Server,
  type User,
} from "@/lib/types";
import { useApp } from "./AppContext";
import { CommunityTab } from "./Community";
import { Avatar, ServerIcon } from "./Avatar";
import { Modal } from "./Modal";
import { EmojiTab, InvitesTab, RolesTab } from "./ServerAdmin";
import { SoundsTab, StickersTab } from "./Expressions";
import { AppsTab } from "./Apps";
import { WebhooksTab } from "./Webhooks";
import { OutgoingWebhooks } from "./OutgoingWebhooks";
import { uploadMedia } from "@/lib/settings";
import { ShieldCheck } from "lucide-react";

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

const TIMEOUTS: [number, string][] = [
  [60, "60s"],
  [300, "5m"],
  [600, "10m"],
  [3600, "1h"],
  [86400, "1d"],
  [604800, "1w"],
];

const DELETE_HISTORY: [number, string][] = [
  [0, "none"],
  [3600, "1h"],
  [21600, "6h"],
  [86400, "1d"],
  [604800, "7d"],
];

function formatDate(iso: string) {
  return new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

// ---------- Member profile with moderator tools ----------

interface History {
  notes: { id: string; author: User | null; content: string; created_at: string }[];
  history: AuditEntry[];
  users: User[];
  banned: boolean;
}

export function MemberModal({ server, member, onClose }: { server: Server; member: Member; onClose: () => void }) {
  const { state } = useApp();
  const { t } = useT();
  const me = state.me;
  const perms = server.permissions;
  const isSelf = member.user.id === me?.id;
  const isOwner = member.user.id === server.owner_id;
  const canModerate = !isSelf && !isOwner;
  const canTimeout = canModerate && has(perms, Perm.MODERATE_MEMBERS);
  const canKick = canModerate && has(perms, Perm.KICK_MEMBERS);
  const canBan = canModerate && has(perms, Perm.BAN_MEMBERS);
  const isMod = has(perms, Perm.MODERATE_MEMBERS) || has(perms, Perm.KICK_MEMBERS) || has(perms, Perm.BAN_MEMBERS);
  const [reason, setReason] = useState("");
  const [deleteSecs, setDeleteSecs] = useState(3600);
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const [confirm, setConfirm] = useState<"kick" | "ban" | "softban" | null>(null);
  const [hist, setHist] = useState<History | null>(null);
  const [note, setNote] = useState("");
  const live = state.members[server.id]?.find((m) => m.user.id === member.user.id) ?? member;
  const roles = server.roles.filter((r) => live.roles.includes(r.id)).sort((a, b) => b.position - a.position);

  const loadHistory = useCallback(() => {
    if (!isMod) return;
    api<History>("GET", `/servers/${server.id}/members/${member.user.id}/moderation`)
      .then(setHist)
      .catch(() => {});
  }, [isMod, server.id, member.user.id]);
  useEffect(loadHistory, [loadHistory]);

  const run = async (fn: () => Promise<unknown>, ok: string, close = false) => {
    setError("");
    try {
      await fn();
      setDone(ok);
      setConfirm(null);
      loadHistory();
      if (close) setTimeout(onClose, 600);
    } catch (e) {
      setError(errText(e));
    }
  };
  const base = `/servers/${server.id}`;
  const uid = member.user.id;
  const userName = (id: string | null) => {
    const u = hist?.users.find((x) => x.id === id);
    return id ? (u ? displayName(u) : id) : t("common.mod.automod");
  };

  return (
    <Modal title={live.nickname || displayName(member.user)} onClose={onClose}>
      <div className="member-card">
        <Avatar user={member.user} size={64} />
        <div className="stack tight">
          <strong>@{member.user.username}</strong>
          <span className="muted">{t("common.mod.joined", { date: formatDate(live.joined_at) })}</span>
          <span className="muted">{t("common.mod.account_created", { date: formatDate(member.user.created_at) })}</span>
          {timedOut(live) && (
            <span className="warn-chip">{t("common.mod.timed_out_until", { date: formatDate(live.communication_disabled_until!) })}</span>
          )}
          {hist?.banned && <span className="warn-chip">{t("common.mod.banned")}</span>}
        </div>
      </div>
      {roles.length > 0 && (
        <ul className="role-chips">
          {roles.map((r) => (
            <li key={r.id} style={{ borderColor: r.color ? `#${r.color.toString(16).padStart(6, "0")}` : undefined }}>
              {r.name}
            </li>
          ))}
        </ul>
      )}

      {(canTimeout || canKick || canBan) && (
        <section className="stack mod-actions" aria-label={t("common.mod.actions")}>
          <h3>{t("common.mod.actions")}</h3>
          <label>
            {t("common.mod.reason")}
            <input value={reason} onChange={(e) => setReason(e.target.value)} maxLength={512} placeholder={t("common.mod.reason_hint")} />
          </label>
          {canTimeout && (
            <div className="row wrap">
              <span>{t("common.mod.timeout")}:</span>
              {TIMEOUTS.map(([secs, label]) => (
                <button
                  key={secs}
                  onClick={() =>
                    run(() => api("PUT", `${base}/members/${uid}/timeout`, { seconds: secs }, reasonHeader(reason)), t("common.mod.done_timeout"))
                  }
                >
                  {label}
                </button>
              ))}
              {timedOut(live) && (
                <button onClick={() => run(() => api("PUT", `${base}/members/${uid}/timeout`, { seconds: 0 }, reasonHeader(reason)), t("common.mod.done_untimeout"))}>
                  {t("common.mod.remove_timeout")}
                </button>
              )}
            </div>
          )}
          <div className="row wrap">
            {canKick && (
              <button className="danger" onClick={() => setConfirm("kick")}>
                {t("common.mod.kick")}
              </button>
            )}
            {canBan && (
              <>
                <button className="danger" onClick={() => setConfirm("ban")}>
                  {t("common.mod.ban")}
                </button>
                <button className="danger" onClick={() => setConfirm("softban")} title={t("common.mod.softban_hint")}>
                  {t("common.mod.softban")}
                </button>
              </>
            )}
          </div>
          {confirm && (
            <div className="confirm-box stack">
              <p>{t(`common.mod.confirm_${confirm}`, { name: displayName(member.user) })}</p>
              {confirm !== "kick" && (
                <label>
                  {t("common.mod.delete_history")}
                  <select value={deleteSecs} onChange={(e) => setDeleteSecs(Number(e.target.value))}>
                    {DELETE_HISTORY.map(([s, l]) => (
                      <option key={s} value={s}>
                        {t(`common.mod.history_${l}`)}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <div className="row">
                <button onClick={() => setConfirm(null)}>{t("common.actions.cancel")}</button>
                <button
                  className="danger-bg"
                  onClick={() =>
                    confirm === "kick"
                      ? run(() => api("DELETE", `${base}/members/${uid}`, undefined, reasonHeader(reason)), t("common.mod.done_kick"), true)
                      : run(
                          () => api("PUT", `${base}/bans/${uid}`, { delete_message_seconds: deleteSecs, softban: confirm === "softban", reason }),
                          t(confirm === "ban" ? "common.mod.done_ban" : "common.mod.done_softban"),
                          true,
                        )
                  }
                >
                  {t(`common.mod.${confirm}`)}
                </button>
              </div>
            </div>
          )}
          {error && <p className="error" role="alert">{error}</p>}
          {done && <p className="success" role="status">{done}</p>}
        </section>
      )}

      {isMod && hist && (
        <section className="stack" aria-label={t("common.mod.notes")}>
          <h3>{t("common.mod.notes")}</h3>
          <form
            className="row"
            onSubmit={(e) => {
              e.preventDefault();
              if (!note.trim()) return;
              api<History["notes"]>("POST", `${base}/members/${uid}/notes`, { content: note })
                .then((notes) => {
                  setHist({ ...hist, notes });
                  setNote("");
                })
                .catch((e) => setError(errText(e)));
            }}
          >
            <input value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("common.mod.note_hint")} maxLength={1000} />
            <button className="primary" type="submit">
              {t("common.mod.add_note")}
            </button>
          </form>
          <ul className="note-list">
            {hist.notes.map((n) => (
              <li key={n.id}>
                <p>{n.content}</p>
                <small className="muted">
                  {displayName(n.author)} · {formatDate(n.created_at)}{" "}
                  <button
                    className="link danger"
                    onClick={() =>
                      api<History["notes"]>("DELETE", `${base}/members/${uid}/notes/${n.id}`).then((notes) => setHist({ ...hist, notes }))
                    }
                  >
                    {t("common.actions.delete")}
                  </button>
                </small>
              </li>
            ))}
          </ul>
          <h3>{t("common.mod.history")}</h3>
          {hist.history.length === 0 ? (
            <p className="muted">{t("common.mod.history_empty")}</p>
          ) : (
            <ul className="audit-list">
              {hist.history.map((e) => (
                <AuditRow key={e.id} e={e} name={userName} />
              ))}
            </ul>
          )}
        </section>
      )}
    </Modal>
  );
}

function AuditRow({ e, name }: { e: AuditEntry; name: (id: string | null) => string }) {
  const { t } = useT();
  const label = t(`common.audit.${e.action}`, { actor: name(e.actor_id), target: e.target_id ? name(e.target_id) : "" });
  const extra = e.changes
    ? Object.entries(e.changes)
        .filter(([k, v]) => v !== null && v !== "" && typeof v !== "object" && k !== "rule_id")
        .map(([k, v]) => `${k.replace(/_id$/, "").replace(/_/g, " ")}: ${k.endsWith("_id") ? name(String(v)) : v}`)
        .join(" · ")
    : "";
  return (
    <li>
      <span>{label.startsWith("common.audit.") ? `${name(e.actor_id)}: ${e.action}` : label}</span>
      {e.reason && <span className="muted"> — {e.reason}</span>}
      {extra && <small className="muted audit-extra">{extra}</small>}
      <small className="muted">{formatDate(e.created_at)}</small>
    </li>
  );
}

// ---------- Server settings ----------

type Tab = "overview" | "flares" | "store" | "roles" | "emoji" | "stickers" | "soundboard" | "integrations" | "apps" | "invites" | "community" | "safety" | "automod" | "audit" | "bans";

export function ServerSettings({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const p = server.permissions;
  const tabs: Tab[] = [];
  if (has(p, Perm.MANAGE_SERVER)) tabs.push("overview", "flares", "store");
  if (has(p, Perm.MANAGE_ROLES)) tabs.push("roles");
  if (has(p, Perm.MANAGE_EXPRESSIONS)) tabs.push("emoji", "stickers", "soundboard");
  if (has(p, Perm.MANAGE_WEBHOOKS)) tabs.push("integrations");
  if (has(p, Perm.MANAGE_SERVER)) tabs.push("apps");
  if (has(p, Perm.MANAGE_SERVER)) tabs.push("invites", "community", "safety", "automod");
  if (has(p, Perm.VIEW_AUDIT_LOG)) tabs.push("audit");
  if (has(p, Perm.BAN_MEMBERS)) tabs.push("bans");
  const [tab, setTab] = useState<Tab>(tabs[0] ?? "overview");
  return (
    <Modal title={t("common.settings.title", { name: server.name })} onClose={onClose}>
      <div className="settings-modal">
        <nav className="tabs" role="tablist">
          {tabs.map((x) => (
            <button key={x} role="tab" aria-selected={tab === x} className={tab === x ? "active" : ""} onClick={() => setTab(x)}>
              {x === "flares" ? t("billing.flares.server_title") : x === "store" ? t("billing.store.tab") : t(`common.settings.tab_${x}`)}
            </button>
          ))}
        </nav>
        <div className="settings-pane">
          {tab === "overview" && <OverviewTab server={server} />}
          {tab === "flares" && <FlaresTab server={server} />}
          {tab === "store" && <StoreTab server={server} />}
          {tab === "roles" && <RolesTab server={server} />}
          {tab === "emoji" && <EmojiTab server={server} />}
          {tab === "stickers" && <StickersTab server={server} />}
          {tab === "soundboard" && <SoundsTab server={server} />}
          {tab === "integrations" && (
            <div className="stack">
              <WebhooksTab server={server} />
              <OutgoingWebhooks server={server} />
            </div>
          )}
          {tab === "apps" && <AppsTab server={server} />}
          {tab === "invites" && <InvitesTab server={server} />}
          {tab === "community" && <CommunityTab server={server} />}
          {tab === "safety" && <SafetyTab server={server} />}
          {tab === "automod" && <AutoModTab server={server} />}
          {tab === "audit" && <AuditTab server={server} />}
          {tab === "bans" && <BansTab server={server} />}
        </div>
      </div>
    </Modal>
  );
}

function useSave(server: Server) {
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const save = async (patch: Record<string, unknown>) => {
    setError("");
    setSaved(false);
    try {
      await api("PATCH", `/servers/${server.id}`, patch);
      setSaved(true);
    } catch (e) {
      setError(errText(e));
    }
  };
  return { error, saved, save };
}

function OverviewTab({ server }: { server: Server }) {
  const { t } = useT();
  const [name, setName] = useState(server.name);
  const [description, setDescription] = useState(server.description ?? "");
  const { error, saved, save } = useSave(server);
  const [uploadError, setUploadError] = useState("");
  const pickIcon = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setUploadError("");
    try {
      save({ icon_url: await uploadMedia(file) });
    } catch (err) {
      setUploadError(err instanceof Error ? err.message : String(err));
    }
  };
  return (
    <form
      className="stack"
      onSubmit={(e) => {
        e.preventDefault();
        save({ name, description });
      }}
    >
      <div className="row server-icon-edit">
        <span className="server-icon-preview">
          <ServerIcon name={server.name} icon={server.icon_url} size={80} />
        </span>
        <div className="stack">
          <label className="button-like">
            {t("common.settings.icon_upload")}
            <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" onChange={pickIcon} hidden />
          </label>
          {server.icon_url && (
            <button type="button" onClick={() => save({ icon_url: "" })}>
              {t("common.settings.icon_remove")}
            </button>
          )}
          <p className="muted small">{t("common.settings.icon_hint")}</p>
        </div>
      </div>
      {uploadError && <p className="error">{uploadError}</p>}
      <label>
        {t("common.settings.name")}
        <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required />
      </label>
      <label>
        {t("common.settings.description")}
        <textarea value={description} onChange={(e) => setDescription(e.target.value)} maxLength={1024} rows={3} />
      </label>
      <button className="primary" type="submit">
        {t("common.actions.save")}
      </button>
      {error && <p className="error">{error}</p>}
      {saved && <p className="success">{t("common.settings.saved")}</p>}
    </form>
  );
}

function SafetyTab({ server }: { server: Server }) {
  const { state } = useApp();
  const { t } = useT();
  const { error, saved, save } = useSave(server);
  const isOwner = server.owner_id === state.me?.id;
  const textChannels = server.channels.filter((c) => c.type === ChannelType.TEXT);
  const paused = server.joins_paused_until && new Date(server.joins_paused_until).getTime() > Date.now();
  return (
    <div className="stack">
      <label>
        {t("common.settings.verification")}
        <select value={server.verification_level ?? 0} onChange={(e) => save({ verification_level: Number(e.target.value) })}>
          {[0, 1, 2, 3].map((l) => (
            <option key={l} value={l}>
              {t(`common.settings.verification_${l}`)}
            </option>
          ))}
        </select>
      </label>
      <p className="muted small">{t("common.settings.verification_hint")}</p>
      <label className="check">
        <input type="checkbox" checked={!!server.raid_protection} onChange={(e) => save({ raid_protection: e.target.checked })} />
        {t("common.settings.raid_protection")}
      </label>
      <p className="muted small">{t("common.settings.raid_hint")}</p>
      <div className="row wrap">
        {paused ? (
          <>
            <span className="warn-chip">{t("common.settings.joins_paused", { date: formatDate(server.joins_paused_until!) })}</span>
            <button onClick={() => save({ pause_joins_minutes: 0 })}>{t("common.settings.resume_joins")}</button>
          </>
        ) : (
          <button onClick={() => save({ pause_joins_minutes: 60 })}>{t("common.settings.pause_joins")}</button>
        )}
      </div>
      <label>
        {t("common.settings.alert_channel")}
        <select value={server.alert_channel_id ?? ""} onChange={(e) => save({ alert_channel_id: e.target.value })}>
          <option value="">{t("common.settings.none")}</option>
          {textChannels.map((c) => (
            <option key={c.id} value={c.id}>
              #{c.name}
            </option>
          ))}
        </select>
      </label>
      <label className="check">
        <input
          type="checkbox"
          checked={(server.mfa_level ?? 0) > 0}
          disabled={!isOwner}
          onChange={(e) => save({ mfa_level: e.target.checked ? 1 : 0 })}
        />
        {t("common.settings.mfa_required")}
      </label>
      <p className="muted small">{t(isOwner ? "common.settings.mfa_hint" : "common.settings.mfa_owner_only")}</p>
      {error && <p className="error">{error}</p>}
      {saved && <p className="success">{t("common.settings.saved")}</p>}
    </div>
  );
}

const KINDS: AutoModRule["kind"][] = ["keyword", "regex", "mention_spam", "links", "spam"];
const lines = (s: string) =>
  s
    .split(/[\n,]/)
    .map((x) => x.trim())
    .filter(Boolean);

function AutoModTab({ server }: { server: Server }) {
  const { t } = useT();
  const [rules, setRules] = useState<AutoModRule[] | null>(null);
  const [editing, setEditing] = useState<AutoModRule | "new" | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(() => {
    api<AutoModRule[]>("GET", `/servers/${server.id}/automod/rules`).then(setRules).catch((e) => setError(errText(e)));
  }, [server.id]);
  useEffect(load, [load]);

  if (editing) {
    return (
      <RuleEditor
        server={server}
        rule={editing === "new" ? null : editing}
        onDone={() => {
          setEditing(null);
          load();
        }}
      />
    );
  }
  return (
    <div className="stack">
      <p className="muted small">{t("common.automod.intro")}</p>
      <button className="primary" onClick={() => setEditing("new")}>
        {t("common.automod.new_rule")}
      </button>
      {error && <p className="error">{error}</p>}
      <ul className="rule-list">
        {rules?.map((r) => (
          <li key={r.id}>
            <label className="check">
              <input
                type="checkbox"
                checked={r.enabled}
                onChange={(e) =>
                  api("PATCH", `/servers/${server.id}/automod/rules/${r.id}`, { enabled: e.target.checked })
                    .then(load)
                    .catch((err) => setError(errText(err)))
                }
                aria-label={t("common.automod.enabled")}
              />
              <strong>{r.name}</strong>
            </label>
            <span className="muted">{t(`common.automod.kind_${r.kind}`)}</span>
            <span className="row">
              <button onClick={() => setEditing(r)}>{t("common.actions.edit")}</button>
              <button
                className="danger"
                onClick={() => api("DELETE", `/servers/${server.id}/automod/rules/${r.id}`).then(load).catch((e) => setError(errText(e)))}
              >
                {t("common.actions.delete")}
              </button>
            </span>
          </li>
        ))}
        {rules?.length === 0 && <li className="muted">{t("common.automod.none")}</li>}
      </ul>
    </div>
  );
}

function RuleEditor({ server, rule, onDone }: { server: Server; rule: AutoModRule | null; onDone: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(rule?.name ?? "");
  const [kind, setKind] = useState<AutoModRule["kind"]>(rule?.kind ?? "keyword");
  const c = rule?.config ?? {};
  const [keywords, setKeywords] = useState((c.keywords ?? []).join("\n"));
  const [allow, setAllow] = useState((c.allow ?? []).join("\n"));
  const [patterns, setPatterns] = useState((c.patterns ?? []).join("\n"));
  const [mentionLimit, setMentionLimit] = useState(c.mention_limit ?? 5);
  const [blockAll, setBlockAll] = useState(!!c.block_all_links);
  const [blockInvites, setBlockInvites] = useState(!!c.block_invites);
  const [blocked, setBlocked] = useState((c.blocked_domains ?? []).join("\n"));
  const [allowed, setAllowed] = useState((c.allowed_domains ?? []).join("\n"));
  const [dupes, setDupes] = useState(c.max_duplicates ?? 3);
  const [flood, setFlood] = useState(c.max_messages ?? 10);
  const [windowSecs, setWindowSecs] = useState(c.window_seconds ?? 30);
  const [block, setBlock] = useState(rule?.actions.block ?? true);
  const [alert, setAlert] = useState(rule?.actions.alert ?? true);
  const [timeout, setTimeoutSecs] = useState(rule?.actions.timeout_seconds ?? 0);
  const [message, setMessage] = useState(rule?.actions.message ?? "");
  const [exemptRoles, setExemptRoles] = useState<string[]>(rule?.exempt_roles ?? []);
  const [exemptChannels, setExemptChannels] = useState<string[]>(rule?.exempt_channels ?? []);
  const [error, setError] = useState("");

  const config = () => {
    switch (kind) {
      case "keyword":
        return { keywords: lines(keywords), allow: lines(allow) };
      case "regex":
        return { patterns: patterns.split("\n").map((x) => x.trim()).filter(Boolean) };
      case "mention_spam":
        return { mention_limit: mentionLimit };
      case "links":
        return { block_all_links: blockAll, block_invites: blockInvites, blocked_domains: lines(blocked), allowed_domains: lines(allowed) };
      case "spam":
        return { max_duplicates: dupes, max_messages: flood, window_seconds: windowSecs };
    }
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    const body = {
      name,
      kind,
      config: config(),
      actions: { block, alert, timeout_seconds: timeout, message: message || undefined },
      exempt_roles: exemptRoles,
      exempt_channels: exemptChannels,
    };
    try {
      if (rule) await api("PATCH", `/servers/${server.id}/automod/rules/${rule.id}`, body);
      else await api("POST", `/servers/${server.id}/automod/rules`, body);
      onDone();
    } catch (err) {
      setError(errText(err));
    }
  };

  const toggle = (list: string[], set: (v: string[]) => void, id: string) =>
    set(list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);

  return (
    <form className="stack" onSubmit={submit}>
      <label>
        {t("common.automod.rule_name")}
        <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required />
      </label>
      <label>
        {t("common.automod.type")}
        <select value={kind} onChange={(e) => setKind(e.target.value as AutoModRule["kind"])} disabled={!!rule}>
          {KINDS.map((k) => (
            <option key={k} value={k}>
              {t(`common.automod.kind_${k}`)}
            </option>
          ))}
        </select>
      </label>
      {kind === "keyword" && (
        <>
          <label>
            {t("common.automod.keywords")}
            <textarea rows={4} value={keywords} onChange={(e) => setKeywords(e.target.value)} placeholder={"badword\n*scam*\nspoiler*"} />
          </label>
          <p className="muted small">{t("common.automod.keywords_hint")}</p>
          <label>
            {t("common.automod.allow")}
            <textarea rows={2} value={allow} onChange={(e) => setAllow(e.target.value)} />
          </label>
        </>
      )}
      {kind === "regex" && (
        <>
          <label>
            {t("common.automod.patterns")}
            <textarea rows={4} value={patterns} onChange={(e) => setPatterns(e.target.value)} placeholder={"\\bfree\\s+nitro\\b"} />
          </label>
          <p className="muted small">{t("common.automod.patterns_hint")}</p>
        </>
      )}
      {kind === "mention_spam" && (
        <label>
          {t("common.automod.mention_limit")}
          <input type="number" min={1} max={50} value={mentionLimit} onChange={(e) => setMentionLimit(Number(e.target.value))} />
        </label>
      )}
      {kind === "links" && (
        <>
          <label className="check">
            <input type="checkbox" checked={blockInvites} onChange={(e) => setBlockInvites(e.target.checked)} />
            {t("common.automod.block_invites")}
          </label>
          <label>
            {t("common.automod.blocked_domains")}
            <textarea rows={3} value={blocked} onChange={(e) => setBlocked(e.target.value)} placeholder="scam.example" />
          </label>
          <label className="check">
            <input type="checkbox" checked={blockAll} onChange={(e) => setBlockAll(e.target.checked)} />
            {t("common.automod.block_all_links")}
          </label>
          {blockAll && (
            <label>
              {t("common.automod.allowed_domains")}
              <textarea rows={2} value={allowed} onChange={(e) => setAllowed(e.target.value)} placeholder="github.com" />
            </label>
          )}
        </>
      )}
      {kind === "spam" && (
        <div className="row wrap">
          <label>
            {t("common.automod.max_duplicates")}
            <input type="number" min={2} max={20} value={dupes} onChange={(e) => setDupes(Number(e.target.value))} />
          </label>
          <label>
            {t("common.automod.max_messages")}
            <input type="number" min={2} max={100} value={flood} onChange={(e) => setFlood(Number(e.target.value))} />
          </label>
          <label>
            {t("common.automod.window")}
            <input type="number" min={5} max={600} value={windowSecs} onChange={(e) => setWindowSecs(Number(e.target.value))} />
          </label>
        </div>
      )}
      <fieldset className="stack">
        <legend>{t("common.automod.actions")}</legend>
        <label className="check">
          <input type="checkbox" checked={block} onChange={(e) => setBlock(e.target.checked)} />
          {t("common.automod.action_block")}
        </label>
        {block && (
          <label>
            {t("common.automod.block_message")}
            <input value={message} onChange={(e) => setMessage(e.target.value)} maxLength={150} />
          </label>
        )}
        <label className="check">
          <input type="checkbox" checked={alert} onChange={(e) => setAlert(e.target.checked)} />
          {t("common.automod.action_alert")}
        </label>
        <label>
          {t("common.automod.action_timeout")}
          <select value={timeout} onChange={(e) => setTimeoutSecs(Number(e.target.value))}>
            <option value={0}>{t("common.settings.none")}</option>
            {TIMEOUTS.map(([s, l]) => (
              <option key={s} value={s}>
                {l}
              </option>
            ))}
          </select>
        </label>
      </fieldset>
      <details>
        <summary>{t("common.automod.exemptions")}</summary>
        <div className="chip-picker">
          {server.roles
            .filter((r) => r.id !== server.id)
            .map((r) => (
              <label key={r.id} className="check">
                <input type="checkbox" checked={exemptRoles.includes(r.id)} onChange={() => toggle(exemptRoles, setExemptRoles, r.id)} />
                @{r.name}
              </label>
            ))}
          {server.channels
            .filter((ch) => ch.type === ChannelType.TEXT || ch.type === ChannelType.CATEGORY)
            .map((ch) => (
              <label key={ch.id} className="check">
                <input type="checkbox" checked={exemptChannels.includes(ch.id)} onChange={() => toggle(exemptChannels, setExemptChannels, ch.id)} />
                {ch.type === ChannelType.CATEGORY ? ch.name : `#${ch.name}`}
              </label>
            ))}
        </div>
      </details>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="row">
        <button type="button" onClick={onDone}>
          {t("common.actions.cancel")}
        </button>
        <button className="primary" type="submit">
          {t("common.actions.save")}
        </button>
      </div>
    </form>
  );
}

function AuditTab({ server }: { server: Server }) {
  const { t } = useT();
  const [data, setData] = useState<{ entries: AuditEntry[]; users: User[] } | null>(null);
  const [action, setAction] = useState("");
  const [error, setError] = useState("");
  const [more, setMore] = useState(true);
  const load = useCallback(
    (before?: string) => {
      const q = new URLSearchParams({ limit: "50" });
      if (action) q.set("action", action);
      if (before) q.set("before", before);
      api<{ entries: AuditEntry[]; users: User[] }>("GET", `/servers/${server.id}/audit-log?${q}`)
        .then((d) => {
          setMore(d.entries.length === 50);
          setData((prev) =>
            before && prev ? { entries: [...prev.entries, ...d.entries], users: [...prev.users, ...d.users] } : d,
          );
        })
        .catch((e) => setError(errText(e)));
    },
    [server.id, action],
  );
  useEffect(() => load(), [load]);
  const name = (id: string | null) => {
    if (!id) return t("common.mod.automod");
    const u = data?.users.find((x) => x.id === id);
    if (u) return displayName(u);
    const ch = server.channels.find((c) => c.id === id);
    if (ch) return `#${ch.name}`;
    const r = server.roles.find((x) => x.id === id);
    return r ? `@${r.name}` : id;
  };
  const actions = [
    "member_kick",
    "member_ban_add",
    "member_ban_remove",
    "member_softban",
    "member_timeout",
    "member_timeout_remove",
    "member_role_add",
    "member_role_remove",
    "message_delete",
    "message_bulk_delete",
    "channel_create",
    "channel_update",
    "channel_delete",
    "role_create",
    "role_update",
    "role_delete",
    "server_update",
    "invite_create",
    "invite_delete",
    "automod_block",
    "automod_alert",
    "automod_timeout",
    "automod_rule_create",
    "automod_rule_update",
    "automod_rule_delete",
    "raid_detected",
  ];
  return (
    <div className="stack">
      <label>
        {t("common.audit.filter")}
        <select value={action} onChange={(e) => setAction(e.target.value)}>
          <option value="">{t("common.audit.all")}</option>
          {actions.map((a) => (
            <option key={a} value={a}>
              {a.replace(/_/g, " ")}
            </option>
          ))}
        </select>
      </label>
      {error && <p className="error">{error}</p>}
      <ul className="audit-list">
        {data?.entries.map((e) => (
          <AuditRow key={e.id} e={e} name={name} />
        ))}
        {data?.entries.length === 0 && <li className="muted">{t("common.audit.empty")}</li>}
      </ul>
      {more && data && data.entries.length > 0 && (
        <button onClick={() => load(data.entries[data.entries.length - 1].id)}>{t("common.chat.load_more")}</button>
      )}
    </div>
  );
}

function BansTab({ server }: { server: Server }) {
  const { t } = useT();
  const [bans, setBans] = useState<{ user: User | null; user_id: string; reason: string | null; created_at: string }[] | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(() => {
    api<typeof bans>("GET", `/servers/${server.id}/bans`).then(setBans).catch((e) => setError(errText(e)));
  }, [server.id]);
  useEffect(load, [load]);
  return (
    <div className="stack">
      {error && <p className="error">{error}</p>}
      <ul className="ban-list">
        {bans?.map((b) => (
          <li key={b.user_id}>
            <Avatar user={b.user ?? undefined} size={32} />
            <span className="stack tight">
              <strong>{b.user ? displayName(b.user) : b.user_id}</strong>
              <small className="muted">{b.reason || t("common.mod.no_reason")}</small>
            </span>
            <button onClick={() => api("DELETE", `/servers/${server.id}/bans/${b.user_id}`).then(load).catch((e) => setError(errText(e)))}>
              {t("common.mod.unban")}
            </button>
          </li>
        ))}
        {bans?.length === 0 && <li className="muted">{t("common.mod.no_bans")}</li>}
      </ul>
    </div>
  );
}

// ---------- Chat pieces ----------

/** An AutoMod or raid-protection alert, shown in the server's alert channel. */
export function AutoModAlert({ message }: { message: Message }) {
  const { t } = useT();
  const { state } = useApp();
  let info: { rule_name?: string; channel_id?: string; matched?: string } = {};
  try {
    info = JSON.parse(message.embeds.find((e) => e.type === "automod")?.description ?? "{}");
  } catch {}
  const server = message.server_id ? state.servers[message.server_id] : undefined;
  const ch = server?.channels.find((c) => c.id === info.channel_id);
  return (
    <div className="automod-alert" role="note">
      <strong className="with-icon"><ShieldCheck /> {t("common.mod.automod")}</strong>{" "}
      <span>
        {ch
          ? t("common.mod.alert_in", { name: displayName(message.author), rule: info.rule_name ?? "", channel: `#${ch.name}` })
          : t("common.mod.alert", { name: displayName(message.author), rule: info.rule_name ?? "" })}
      </span>
      {message.content && <blockquote>{message.content}</blockquote>}
      {info.matched && <small className="muted">{t("common.mod.matched", { matched: info.matched })}</small>}
    </div>
  );
}
