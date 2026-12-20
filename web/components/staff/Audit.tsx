"use client";

import { useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { Empty, errText, formatDate, PageHeader, RankPill, useLoad, type AuditEntry, type StaffView } from "./shared";

const ACTIONS = [
  "user_ban",
  "user_unban",
  "user_suspend",
  "user_unsuspend",
  "user_sign_out",
  "user_reset_2fa",
  "badge_give",
  "badge_remove",
  "staff_add",
  "staff_rank",
  "staff_remove",
  "server_discovery_off",
  "server_discovery_on",
  "server_delete",
  "message_delete",
  "report_resolve",
  "report_dismiss",
  "report_reopen",
  "official_message",
];

/** Audit entries as a timeline. Names link to the user or server. */
export function AuditList({ entries, go, empty }: { entries: AuditEntry[]; go: (v: StaffView) => void; empty: string }) {
  const { t } = useT();
  if (entries.length === 0) return <p className="muted small">{empty}</p>;
  return (
    <ol className="staff-audit">
      {entries.map((e) => (
        <li key={e.id}>
          <span className={`staff-audit-dot action-${e.action.split("_")[0]}`} aria-hidden="true" />
          <div className="stack tight">
            <span>
              <strong>{e.actor_username ? `@${e.actor_username}` : t("staff.audit.cli")}</strong> {e.actor_rank && <RankPill rank={e.actor_rank} />}{" "}
              <span className="muted">{t(`staff.audit.actions.${e.action}`) || e.action}</span>{" "}
              {e.target_user_id && (
                <button className="link" onClick={() => go({ tab: "users", userId: e.target_user_id! })}>
                  @{e.target_username ?? e.target_user_id}
                </button>
              )}
              {e.target_server_id && (
                <>
                  {" · "}
                  {e.target_server_name ? (
                    <button className="link" onClick={() => go({ tab: "servers", serverId: e.target_server_id! })}>
                      {e.target_server_name}
                    </button>
                  ) : (
                    <span className="muted">{t("staff.audit.deleted_server")}</span>
                  )}
                </>
              )}
            </span>
            {e.details && <span className="small muted">{e.details}</span>}
            {e.reason && <span className="small">{t("staff.users.reason", { reason: e.reason })}</span>}
            <span className="small muted">
              {formatDate(e.created_at)}
              {e.ip && <> · {e.ip}</>}
            </span>
          </div>
        </li>
      ))}
    </ol>
  );
}

export function AuditPage({ go }: { go: (v: StaffView) => void }) {
  const { t } = useT();
  const [action, setAction] = useState("");
  const { data, setData, error } = useLoad<AuditEntry[]>(`/staff/audit?limit=50${action ? `&action=${action}` : ""}`);
  const [more, setMore] = useState(true);
  const [moreError, setMoreError] = useState("");
  const loadMore = async () => {
    if (!data?.length) return;
    try {
      const next = await api<AuditEntry[]>("GET", `/staff/audit?limit=50&before=${data[data.length - 1].id}${action ? `&action=${action}` : ""}`);
      setData([...data, ...next]);
      setMore(next.length === 50);
    } catch (e) {
      setMoreError(errText(e));
    }
  };
  return (
    <>
      <PageHeader title={t("staff.nav.audit")} sub={t("staff.audit.sub")}>
        <select
          value={action}
          onChange={(e) => {
            setAction(e.target.value);
            setMore(true);
          }}
          aria-label={t("staff.audit.filter")}
        >
          <option value="">{t("staff.audit.all_actions")}</option>
          {ACTIONS.map((a) => (
            <option key={a} value={a}>
              {t(`staff.audit.actions.${a}`)}
            </option>
          ))}
        </select>
      </PageHeader>
      {error && <p className="error" role="alert">{error}</p>}
      {data && data.length === 0 && <Empty>{t("staff.audit.none")}</Empty>}
      {data && data.length > 0 && (
        <section className="staff-card">
          <AuditList entries={data} go={go} empty="" />
          {more && data.length >= 50 && (
            <button onClick={loadMore} className="staff-more">
              {t("staff.common.load_more")}
            </button>
          )}
          {moreError && <p className="error">{moreError}</p>}
        </section>
      )}
    </>
  );
}
