"use client";

import { useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { User } from "@/lib/types";
import { ArrowLeft, Ban, KeyRound, LogOut, Search, ShieldCheck, ShieldOff, Timer, TimerOff, X } from "lucide-react";
import { Avatar, ServerIcon } from "../Avatar";
import { BadgeIcon } from "../Profile";
import { AuditList } from "./Audit";
import {
  Empty,
  errText,
  formatDate,
  formatNumber,
  isSuspended,
  PageHeader,
  RankPill,
  StandingPill,
  useLoad,
  type AuditEntry,
  type Badge,
  type ReasonRequest,
  type StaffMe,
  type StaffUser,
  type StaffView,
} from "./shared";

export function asUser(u: { id: string; username: string; display_name?: string | null; avatar_url?: string | null }): User {
  return {
    id: u.id,
    username: u.username,
    display_name: u.display_name ?? null,
    avatar_url: u.avatar_url ?? null,
    banner_url: null,
    bio: null,
    pronouns: null,
    status_text: null,
    staff_rank: null,
    created_at: "",
    badges: [],
  };
}

const FILTERS = ["all", "banned", "suspended", "staff", "no_mfa"] as const;

export function UsersPage({ go }: { go: (v: StaffView) => void }) {
  const { t } = useT();
  const [q, setQ] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<(typeof FILTERS)[number]>("all");
  const params = new URLSearchParams({ filter });
  if (query) params.set("q", query);
  const { data, error, loading } = useLoad<StaffUser[]>(`/staff/users?${params}`);
  return (
    <>
      <PageHeader title={t("staff.nav.users")} sub={t("staff.users.sub")} />
      <form
        className="staff-search"
        onSubmit={(e) => {
          e.preventDefault();
          setQuery(q.trim());
        }}
      >
        <Search aria-hidden="true" />
        <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("staff.users.search")} aria-label={t("staff.users.search")} />
        {q && (
          <button type="button" className="icon-button" aria-label={t("staff.common.clear")} onClick={() => { setQ(""); setQuery(""); }}>
            <X />
          </button>
        )}
      </form>
      <div className="staff-chips" role="group" aria-label={t("staff.common.filter")}>
        {FILTERS.map((f) => (
          <button key={f} className={filter === f ? "active" : ""} aria-pressed={filter === f} onClick={() => setFilter(f)}>
            {t(`staff.users.filter_${f}`)}
          </button>
        ))}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {data && data.length === 0 && <Empty>{t("staff.users.none")}</Empty>}
      {data && data.length > 0 && (
        <div className="staff-table-wrap" aria-busy={loading}>
          <table className="staff-table">
            <thead>
              <tr>
                <th>{t("staff.users.col_user")}</th>
                <th>{t("staff.users.col_email")}</th>
                <th>{t("staff.users.col_joined")}</th>
                <th>{t("staff.users.col_status")}</th>
              </tr>
            </thead>
            <tbody>
              {data.map((u) => (
                <tr key={u.id} className="clickable" onClick={() => go({ tab: "users", userId: u.id })}>
                  <td>
                    <button className="staff-user-cell" onClick={() => go({ tab: "users", userId: u.id })}>
                      <Avatar user={asUser(u)} size={32} status={u.online ? "online" : undefined} />
                      <span className="stack tight truncate">
                        <strong className="truncate">{u.display_name ?? u.username}</strong>
                        <span className="muted small truncate">@{u.username}</span>
                      </span>
                    </button>
                  </td>
                  <td className="muted truncate">{u.email}</td>
                  <td className="muted">{formatDate(u.created_at, false)}</td>
                  <td>
                    <span className="row wrap">
                      <RankPill rank={u.staff_rank} />
                      <StandingPill user={u} />
                      {!u.mfa_enabled && u.staff_rank && <span className="staff-pill warn">{t("staff.users.no_2fa")}</span>}
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}

interface UserDetail {
  user: StaffUser;
  badges: Badge[];
  servers: { id: string; name: string; icon_url: string | null; owner: boolean }[];
  sessions: number;
  last_seen: string | null;
  messages: number;
  reports_against: number;
  reports_made: number;
  history: AuditEntry[];
}

export function UserDetailPage({
  me,
  userId,
  go,
  ask,
}: {
  me: StaffMe;
  userId: string;
  go: (v: StaffView) => void;
  ask: (r: ReasonRequest) => void;
}) {
  const { t } = useT();
  const { data, setData, error, reload } = useLoad<UserDetail>(`/staff/users/${userId}`);
  const [badge, setBadge] = useState("");
  const [tier, setTier] = useState("");
  const [msg, setMsg] = useState("");
  const has = (p: string) => me.permissions.includes(p as never);

  if (error) return <p className="error" role="alert">{error}</p>;
  if (!data) return <p className="muted">{t("staff.common.loading")}</p>;
  const u = data.user;
  const myLevel = me.ranks.length - me.ranks.indexOf(me.rank);
  const theirLevel = u.staff_rank ? me.ranks.length - me.ranks.indexOf(u.staff_rank) : 0;
  const outranked = u.staff_rank === "owner" || (me.rank !== "owner" && theirLevel >= myLevel);
  const canAct = !outranked;

  const act = (action: string, opts: Partial<ReasonRequest>) =>
    ask({
      title: opts.title ?? "",
      body: opts.body ?? "",
      confirm: opts.confirm ?? t("staff.common.confirm"),
      danger: opts.danger,
      required: opts.required,
      duration: opts.duration,
      run: async ({ reason, hours }) => {
        const r = await api<{ user: StaffUser }>("POST", `/staff/users/${u.id}/${action}`, { reason, hours });
        setData((d) => (d ? { ...d, user: r.user } : d));
        reload();
      },
    });

  const giveBadge = async () => {
    if (!badge) return;
    try {
      const r = await api<{ badges: Badge[] }>("PUT", `/staff/users/${u.id}/badges/${badge}`, { tier: badge === "bug_hunter" ? tier || null : null });
      setData((d) => (d ? { ...d, badges: r.badges } : d));
      setBadge("");
      setMsg("");
      reload();
    } catch (e) {
      setMsg(errText(e));
    }
  };
  const removeBadge = async (id: string) => {
    try {
      const r = await api<{ badges: Badge[] }>("DELETE", `/staff/users/${u.id}/badges/${id}`);
      setData((d) => (d ? { ...d, badges: r.badges } : d));
      reload();
    } catch (e) {
      setMsg(errText(e));
    }
  };

  const assignable = me.ranks.filter((r) => r !== "owner" && (me.rank === "owner" || me.ranks.length - me.ranks.indexOf(r) < myLevel));
  const badgeChoices = [...(has("give_badges") ? me.grantable_badges : []), ...(has("give_staff_badges") && u.staff_rank ? me.staff_badges : [])].filter(
    (b) => !data.badges.some((x) => x.id === b),
  );
  const removable = (id: string) =>
    id !== "founder" && (me.staff_badges.includes(id) || !me.grantable_badges.includes(id) ? has("give_staff_badges") : has("give_badges"));

  return (
    <>
      <button className="staff-back" onClick={() => go({ tab: "users" })}>
        <ArrowLeft aria-hidden="true" /> {t("staff.users.back")}
      </button>
      <section className="staff-profile">
        <div className="staff-profile-banner" />
        <div className="staff-profile-head">
          <Avatar user={asUser(u)} size={80} status={u.online ? "online" : "offline"} />
          <div className="stack tight">
            <h1>{u.display_name ?? u.username}</h1>
            <span className="muted">@{u.username}</span>
            <span className="row wrap">
              <RankPill rank={u.staff_rank} />
              <StandingPill user={u} />
              {data.badges.map((b) => (
                <span key={b.id} className="staff-badge" title={t(`common.badges.${b.id}`)}>
                  <BadgeIcon id={b.id} />
                </span>
              ))}
            </span>
          </div>
        </div>
        {(u.banned || isSuspended(u)) && (
          <p className="staff-alert bad">
            {u.banned ? t("staff.users.banned_note") : t("staff.users.suspended_note", { date: formatDate(u.suspended_until) })}
            {u.ban_reason && <> · {t("staff.users.reason", { reason: u.ban_reason })}</>}
          </p>
        )}
        <dl className="staff-facts">
          <div><dt>{t("staff.users.col_email")}</dt><dd>{u.email}</dd></div>
          <div><dt>{t("staff.users.id")}</dt><dd><code>{u.id}</code></dd></div>
          <div><dt>{t("staff.users.col_joined")}</dt><dd>{formatDate(u.created_at)}</dd></div>
          <div><dt>{t("staff.users.last_seen")}</dt><dd>{u.online ? t("staff.users.online_now") : formatDate(data.last_seen) || t("staff.users.never")}</dd></div>
          <div><dt>{t("staff.users.two_factor")}</dt><dd>{u.mfa_enabled ? t("staff.users.on") : t("staff.users.off")}</dd></div>
          <div><dt>{t("staff.users.sessions")}</dt><dd>{formatNumber(data.sessions)}</dd></div>
          <div><dt>{t("staff.users.messages")}</dt><dd>{formatNumber(data.messages)}</dd></div>
          <div><dt>{t("staff.users.reports")}</dt><dd>{t("staff.users.reports_value", { against: data.reports_against, made: data.reports_made })}</dd></div>
        </dl>
      </section>

      <section className="staff-card">
        <h2>{t("staff.users.actions")}</h2>
        {outranked && <p className="muted small">{t("staff.users.outranked")}</p>}
        <div className="row wrap">
          {has("moderate_users") &&
            (u.banned ? (
              <button disabled={!canAct} onClick={() => act("unban", { title: t("staff.users.unban_title", { name: u.username }), body: t("staff.users.unban_body"), confirm: t("staff.users.unban") })}>
                <ShieldCheck aria-hidden="true" /> {t("staff.users.unban")}
              </button>
            ) : (
              <button className="danger" disabled={!canAct} onClick={() => act("ban", { title: t("staff.users.ban_title", { name: u.username }), body: t("staff.users.ban_body"), confirm: t("staff.users.ban"), danger: true, required: true })}>
                <Ban aria-hidden="true" /> {t("staff.users.ban")}
              </button>
            ))}
          {has("moderate_users") &&
            !u.banned &&
            (isSuspended(u) ? (
              <button disabled={!canAct} onClick={() => act("unsuspend", { title: t("staff.users.unsuspend_title", { name: u.username }), body: t("staff.users.unsuspend_body"), confirm: t("staff.users.unsuspend") })}>
                <TimerOff aria-hidden="true" /> {t("staff.users.unsuspend")}
              </button>
            ) : (
              <button disabled={!canAct} onClick={() => act("suspend", { title: t("staff.users.suspend_title", { name: u.username }), body: t("staff.users.suspend_body"), confirm: t("staff.users.suspend"), danger: true, required: true, duration: true })}>
                <Timer aria-hidden="true" /> {t("staff.users.suspend")}
              </button>
            ))}
          {(has("moderate_users") || has("reset_mfa")) && (
            <button disabled={!canAct} onClick={() => act("sign-out", { title: t("staff.users.signout_title", { name: u.username }), body: t("staff.users.signout_body"), confirm: t("staff.users.signout") })}>
              <LogOut aria-hidden="true" /> {t("staff.users.signout")}
            </button>
          )}
          {has("reset_mfa") && u.mfa_enabled && (
            <button disabled={!canAct} onClick={() => act("reset-2fa", { title: t("staff.users.reset_title", { name: u.username }), body: t("staff.users.reset_body"), confirm: t("staff.users.reset"), required: true })}>
              <KeyRound aria-hidden="true" /> {t("staff.users.reset")}
            </button>
          )}
          {has("manage_staff") && canAct && (
            <button
              onClick={() =>
                ask({
                  title: t("staff.team.rank_title", { name: u.username }),
                  body: t("staff.team.rank_body"),
                  confirm: t("staff.team.save_rank"),
                  required: true,
                  choices: [
                    ...assignable.map((r) => ({ label: t(`staff.ranks.${r}`), value: r })),
                    { label: t("staff.team.no_rank"), value: "" },
                  ].sort((a, b) => (a.value === (u.staff_rank ?? "") ? -1 : b.value === (u.staff_rank ?? "") ? 1 : 0)),
                  run: async ({ reason, choice }) => {
                    await api("PUT", `/staff/users/${u.id}/rank`, { rank: choice || null, reason });
                    reload();
                  },
                })
              }
            >
              {u.staff_rank ? <ShieldOff aria-hidden="true" /> : <ShieldCheck aria-hidden="true" />} {t("staff.team.change_rank")}
            </button>
          )}
        </div>
      </section>

      {(has("give_badges") || has("give_staff_badges")) && (
        <section className="staff-card">
          <h2>{t("staff.users.badges")}</h2>
          {data.badges.length === 0 && <p className="muted small">{t("staff.users.no_badges")}</p>}
          <ul className="staff-badge-list">
            {data.badges.map((b) => (
              <li key={b.id}>
                <BadgeIcon id={b.id} />
                <span>
                  {t(`common.badges.${b.id}`)}
                  {b.tier && <span className="muted"> · {t(`staff.badges.tier_${b.tier}`)}</span>}
                </span>
                <span className="muted small">{formatDate(b.granted_at, false)}</span>
                {removable(b.id) && (
                  <button className="icon-button" aria-label={t("staff.users.remove_badge", { badge: t(`common.badges.${b.id}`) })} onClick={() => removeBadge(b.id)}>
                    <X />
                  </button>
                )}
              </li>
            ))}
          </ul>
          {badgeChoices.length > 0 && (
            <div className="row wrap">
              <select value={badge} onChange={(e) => setBadge(e.target.value)} aria-label={t("staff.users.give_badge")}>
                <option value="">{t("staff.users.pick_badge")}</option>
                {badgeChoices.map((b) => (
                  <option key={b} value={b}>
                    {t(`common.badges.${b}`)}
                  </option>
                ))}
              </select>
              {badge === "bug_hunter" && (
                <select value={tier} onChange={(e) => setTier(e.target.value)} aria-label={t("staff.badges.tier")}>
                  <option value="">{t("staff.badges.no_tier")}</option>
                  {["bronze", "silver", "gold"].map((x) => (
                    <option key={x} value={x}>
                      {t(`staff.badges.tier_${x}`)}
                    </option>
                  ))}
                </select>
              )}
              <button className="primary" disabled={!badge} onClick={giveBadge}>
                {t("staff.users.give_badge")}
              </button>
            </div>
          )}
          {msg && <p className="error" role="alert">{msg}</p>}
        </section>
      )}

      <section className="staff-card">
        <h2>{t("staff.users.servers", { count: data.servers.length })}</h2>
        {data.servers.length === 0 ? (
          <p className="muted small">{t("staff.users.no_servers")}</p>
        ) : (
          <ul className="staff-server-chips">
            {data.servers.map((s) => (
              <li key={s.id}>
                <button onClick={() => go({ tab: "servers", serverId: s.id })} disabled={!has("view_servers")}>
                  <span className="staff-mini-icon"><ServerIcon name={s.name} icon={s.icon_url} size={24} /></span>
                  <span className="truncate">{s.name}</span>
                  {s.owner && <span className="staff-pill">{t("staff.servers.owner")}</span>}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="staff-card">
        <h2>{t("staff.users.history")}</h2>
        <AuditList entries={data.history} go={go} empty={t("staff.users.no_history")} />
      </section>
    </>
  );
}
