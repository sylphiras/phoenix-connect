"use client";

import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { Badge } from "@/lib/types";
import { Modal } from "../Modal";

export type Perm =
  | "view_users"
  | "moderate_users"
  | "reset_mfa"
  | "give_badges"
  | "give_staff_badges"
  | "manage_staff"
  | "view_servers"
  | "manage_discovery"
  | "delete_servers"
  | "view_reports"
  | "handle_reports"
  | "remove_content"
  | "view_audit"
  | "view_system"
  | "send_official"
  | "view_revenue"
  | "manage_revenue";

export interface StaffMe {
  rank: string;
  permissions: Perm[];
  mfa_enabled: boolean;
  ranks: string[];
  grantable_badges: string[];
  staff_badges: string[];
  instance_name: string;
}

export interface StaffUser {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  email: string;
  staff_rank: string | null;
  banned: boolean;
  ban_reason: string | null;
  suspended_until: string | null;
  mfa_enabled: boolean;
  created_at: string;
  online: boolean;
}

export interface StaffServer {
  id: string;
  name: string;
  icon_url: string | null;
  description: string | null;
  owner_id: string;
  owner_username: string;
  member_count: number;
  community: boolean;
  discoverable: boolean;
  created_at: string;
}

export interface AuditEntry {
  id: string;
  actor_id: string | null;
  actor_username: string | null;
  actor_rank: string | null;
  action: string;
  target_user_id: string | null;
  target_username: string | null;
  target_server_id: string | null;
  target_server_name: string | null;
  details: string | null;
  reason: string | null;
  ip: string | null;
  created_at: string;
}

export interface Report {
  id: string;
  reporter_id: string;
  reporter_username: string | null;
  target_type: "user" | "message" | "server";
  target_id: string;
  reason: string;
  details: string | null;
  status: "open" | "resolved" | "dismissed";
  assigned_to: string | null;
  assigned_username: string | null;
  resolved_by: string | null;
  resolved_username: string | null;
  resolved_at: string | null;
  resolution_note: string | null;
  created_at: string;
  target: {
    exists: boolean;
    username?: string;
    staff_rank?: string | null;
    name?: string;
    owner_id?: string;
    content?: string;
    author_id?: string;
    author_username?: string;
    channel_name?: string | null;
    server_id?: string | null;
    server_name?: string | null;
    attachments?: number;
  };
}

export type { Badge };

/** Where the dashboard is looking. */
export type StaffView =
  | { tab: "overview" }
  | { tab: "reports" }
  | { tab: "users"; userId?: string }
  | { tab: "servers"; serverId?: string }
  | { tab: "team" }
  | { tab: "audit" }
  | { tab: "system" }
  | { tab: "official" }
  | { tab: "revenue" };

export function errText(e: unknown) {
  return e instanceof ApiError || e instanceof Error ? e.message : String(e);
}

/** Load something from the staff API, with loading and error state and a reload function. */
export function useLoad<T>(path: string | null) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const load = useCallback(async () => {
    if (!path) return;
    setLoading(true);
    try {
      setData(await api<T>("GET", path));
      setError("");
    } catch (e) {
      setError(errText(e));
    } finally {
      setLoading(false);
    }
  }, [path]);
  useEffect(() => {
    load();
  }, [load]);
  return { data, setData, error, loading, reload: load };
}

export function formatDate(iso: string | null | undefined, withTime = true) {
  if (!iso) return "";
  return new Date(iso).toLocaleString(undefined, withTime ? { dateStyle: "medium", timeStyle: "short" } : { dateStyle: "medium" });
}

export function formatNumber(n: number) {
  return n.toLocaleString();
}

export function isSuspended(u: { suspended_until: string | null }) {
  return !!u.suspended_until && new Date(u.suspended_until) > new Date();
}

export function RankPill({ rank }: { rank: string | null | undefined }) {
  const { t } = useT();
  if (!rank) return null;
  return <span className={`staff-rank rank-${rank}`}>{t(`staff.ranks.${rank}`)}</span>;
}

/** Banned, suspended, or fine, as a small pill. */
export function StandingPill({ user }: { user: StaffUser }) {
  const { t } = useT();
  if (user.banned) return <span className="staff-pill bad">{t("staff.users.banned")}</span>;
  if (isSuspended(user)) return <span className="staff-pill warn">{t("staff.users.suspended")}</span>;
  return null;
}

export function Empty({ children }: { children: ReactNode }) {
  return <p className="staff-empty muted">{children}</p>;
}

export function PageHeader({ title, sub, children }: { title: string; sub?: string; children?: ReactNode }) {
  return (
    <header className="staff-page-header">
      <div>
        <h1>{title}</h1>
        {sub && <p className="muted small">{sub}</p>}
      </div>
      {children && <div className="row wrap">{children}</div>}
    </header>
  );
}

export interface ReasonRequest {
  title: string;
  /** One line about what will happen. */
  body: string;
  confirm: string;
  danger?: boolean;
  /** A reason is required (goes in the staff audit log). */
  required?: boolean;
  /** Ask how long, for suspensions. */
  duration?: boolean;
  /** Extra select, such as a staff rank. */
  choices?: { label: string; value: string }[];
  run: (input: { reason: string; hours: number; choice: string }) => Promise<void>;
}

const DURATIONS = [1, 6, 24, 72, 168, 720];

/** Confirm a staff action and collect the reason for the audit log. */
export function ReasonModal({ req, onClose }: { req: ReasonRequest; onClose: () => void }) {
  const { t } = useT();
  const [reason, setReason] = useState("");
  const [hours, setHours] = useState(24);
  const [choice, setChoice] = useState(req.choices?.[0]?.value ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (req.required && !reason.trim()) {
      setError(t("staff.reason.required"));
      return;
    }
    setBusy(true);
    try {
      await req.run({ reason: reason.trim(), hours, choice });
      onClose();
    } catch (err) {
      setError(errText(err));
      setBusy(false);
    }
  };
  return (
    <Modal title={req.title} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        <p className="muted small">{req.body}</p>
        {req.choices && (
          <label>
            {t("staff.team.rank")}
            <select value={choice} onChange={(e) => setChoice(e.target.value)}>
              {req.choices.map((c) => (
                <option key={c.value} value={c.value}>
                  {c.label}
                </option>
              ))}
            </select>
          </label>
        )}
        {req.duration && (
          <label>
            {t("staff.reason.duration")}
            <select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
              {DURATIONS.map((h) => (
                <option key={h} value={h}>
                  {t("staff.reason.hours", { count: h })}
                </option>
              ))}
            </select>
          </label>
        )}
        <label>
          {req.required ? t("staff.reason.label_required") : t("staff.reason.label")}
          <textarea value={reason} onChange={(e) => { setReason(e.target.value); setError(""); }} maxLength={512} rows={3} autoFocus />
        </label>
        <p className="muted small">{t("staff.reason.audit_hint")}</p>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row staff-modal-actions">
          <button type="button" onClick={onClose}>
            {t("staff.common.cancel")}
          </button>
          <button type="submit" className={req.danger ? "danger-bg" : "primary"} disabled={busy}>
            {req.confirm}
          </button>
        </div>
      </form>
    </Modal>
  );
}

/** A one-series bar chart of daily counts. Hover or focus a bar for its exact value. */
export function DailyBars({ label, days }: { label: string; days: { date: string; count: number }[] }) {
  const { t } = useT();
  const [hover, setHover] = useState<number | null>(null);
  const max = Math.max(1, ...days.map((d) => d.count));
  const total = days.reduce((a, d) => a + d.count, 0);
  const day = (iso: string) => new Date(`${iso}T00:00:00Z`).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
  const shown = hover !== null ? days[hover] : null;
  return (
    <figure className="staff-chart">
      <figcaption>
        <span>{label}</span>
        <span className="muted small" aria-live="polite">
          {shown ? `${day(shown.date)} · ${formatNumber(shown.count)}` : t("staff.overview.last_14", { count: formatNumber(total) })}
        </span>
      </figcaption>
      <div className="staff-bars" role="list" onMouseLeave={() => setHover(null)}>
        {days.map((d, i) => (
          <div
            key={d.date}
            role="listitem"
            tabIndex={0}
            className={`staff-bar ${hover === i ? "active" : ""}`}
            aria-label={`${day(d.date)}: ${d.count}`}
            onMouseEnter={() => setHover(i)}
            onFocus={() => setHover(i)}
            onBlur={() => setHover(null)}
          >
            <span style={{ height: `${d.count === 0 ? 0 : Math.max(4, (d.count / max) * 100)}%` }} />
          </div>
        ))}
      </div>
      <div className="staff-bars-axis muted">
        <span>{days[0] && day(days[0].date)}</span>
        <span>{days.length > 0 && day(days[days.length - 1].date)}</span>
      </div>
    </figure>
  );
}
