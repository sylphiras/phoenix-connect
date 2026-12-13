"use client";

import { useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { Check, Hand, MessageSquareX, RotateCcw, Server as ServerIcon, User as UserIcon, X } from "lucide-react";
import { Empty, errText, formatDate, PageHeader, useLoad, type ReasonRequest, type Report, type StaffMe, type StaffView } from "./shared";

const TABS = ["open", "mine", "resolved", "dismissed"] as const;
const SEVERE = new Set(["csam", "self_harm", "violence"]);
const HIGH = new Set(["hate", "harassment"]);

export function severity(reason: string) {
  return SEVERE.has(reason) ? "critical" : HIGH.has(reason) ? "high" : "normal";
}

export function ReportsPage({ me, go, ask }: { me: StaffMe; go: (v: StaffView) => void; ask: (r: ReasonRequest) => void }) {
  const { t } = useT();
  const [tab, setTab] = useState<(typeof TABS)[number]>("open");
  const { data, setData, error, reload } = useLoad<Report[]>(`/staff/reports?status=${tab}`);
  const [actionError, setActionError] = useState("");
  const canHandle = me.permissions.includes("handle_reports");
  const canRemove = me.permissions.includes("remove_content");
  const canUsers = me.permissions.includes("view_users");

  const replace = (r: Report) => setData((list) => (list ? list.map((x) => (x.id === r.id ? r : x)) : list));
  const act = async (r: Report, action: string, note?: string) => {
    try {
      const next = await api<Report>("POST", `/staff/reports/${r.id}`, { action, note });
      setActionError("");
      if (["resolve", "dismiss", "reopen"].includes(action)) reload();
      else replace(next);
    } catch (e) {
      setActionError(errText(e));
    }
  };
  const close = (r: Report, action: "resolve" | "dismiss") =>
    ask({
      title: action === "resolve" ? t("staff.reports.resolve_title") : t("staff.reports.dismiss_title"),
      body: action === "resolve" ? t("staff.reports.resolve_body") : t("staff.reports.dismiss_body"),
      confirm: action === "resolve" ? t("staff.reports.resolve") : t("staff.reports.dismiss"),
      run: async ({ reason }) => {
        await api("POST", `/staff/reports/${r.id}`, { action, note: reason });
        reload();
      },
    });

  return (
    <>
      <PageHeader title={t("staff.nav.reports")} sub={canHandle ? t("staff.reports.sub") : t("staff.reports.sub_readonly")} />
      <div className="staff-chips" role="tablist">
        {TABS.filter((x) => canHandle || x !== "mine").map((x) => (
          <button key={x} role="tab" aria-selected={tab === x} className={tab === x ? "active" : ""} onClick={() => setTab(x)}>
            {t(`staff.reports.tab_${x}`)}
          </button>
        ))}
      </div>
      {(error || actionError) && <p className="error" role="alert">{error || actionError}</p>}
      {data && data.length === 0 && <Empty>{tab === "open" || tab === "mine" ? t("staff.reports.clear") : t("staff.reports.none")}</Empty>}
      <ul className="staff-reports">
        {data?.map((r) => {
          return (
            <li key={r.id} className={`staff-report sev-${severity(r.reason)}`}>
              <header className="row wrap">
                <span className={`staff-pill sev-${severity(r.reason)}`}>{t(`common.report.reasons.${r.reason}`)}</span>
                <span className="muted small">
                  {t(`staff.reports.type_${r.target_type}`)} · {t("staff.reports.by", { name: r.reporter_username ?? r.reporter_id })} · {formatDate(r.created_at)}
                </span>
                {r.assigned_username && r.status === "open" && (
                  <span className="staff-pill">{t("staff.reports.claimed_by", { name: r.assigned_username })}</span>
                )}
              </header>
              <ReportTarget report={r} go={go} canUsers={canUsers} />
              {r.details && <p className="staff-report-details">“{r.details}”</p>}
              {r.status !== "open" && (
                <p className="small muted">
                  {t(r.status === "resolved" ? "staff.reports.resolved_by" : "staff.reports.dismissed_by", {
                    name: r.resolved_username ?? "?",
                    date: formatDate(r.resolved_at),
                  })}
                  {r.resolution_note && <> · {r.resolution_note}</>}
                </p>
              )}
              {canHandle && (
                <div className="row wrap staff-report-actions">
                  {r.status === "open" ? (
                    <>
                      {r.assigned_to ? (
                        <button onClick={() => act(r, "unclaim")}>{t("staff.reports.unclaim")}</button>
                      ) : (
                        <button onClick={() => act(r, "claim")}>
                          <Hand aria-hidden="true" /> {t("staff.reports.claim")}
                        </button>
                      )}
                      {canRemove && r.target_type === "message" && r.target.exists && (
                        <button
                          className="danger"
                          onClick={() =>
                            ask({
                              title: t("staff.reports.remove_title"),
                              body: t("staff.reports.remove_body"),
                              confirm: t("staff.reports.remove"),
                              danger: true,
                              required: true,
                              run: async ({ reason }) => {
                                await api("DELETE", `/staff/messages/${r.target_id}`, { reason });
                                await api("POST", `/staff/reports/${r.id}`, { action: "resolve", note: reason });
                                reload();
                              },
                            })
                          }
                        >
                          <MessageSquareX aria-hidden="true" /> {t("staff.reports.remove")}
                        </button>
                      )}
                      <button className="primary" onClick={() => close(r, "resolve")}>
                        <Check aria-hidden="true" /> {t("staff.reports.resolve")}
                      </button>
                      <button onClick={() => close(r, "dismiss")}>
                        <X aria-hidden="true" /> {t("staff.reports.dismiss")}
                      </button>
                    </>
                  ) : (
                    <button onClick={() => act(r, "reopen")}>
                      <RotateCcw aria-hidden="true" /> {t("staff.reports.reopen")}
                    </button>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </>
  );
}

function ReportTarget({ report: r, go, canUsers }: { report: Report; go: (v: StaffView) => void; canUsers: boolean }) {
  const { t } = useT();
  const tg = r.target;
  if (!tg.exists) return <p className="staff-target muted">{t(`staff.reports.gone_${r.target_type}`)}</p>;
  if (r.target_type === "message") {
    return (
      <div className="staff-target">
        <div className="row small">
          <button className="link" disabled={!canUsers} onClick={() => tg.author_id && go({ tab: "users", userId: tg.author_id })}>
            @{tg.author_username}
          </button>
          <span className="muted">
            {tg.server_name ? t("staff.reports.in_channel", { channel: tg.channel_name ?? "?", server: tg.server_name }) : t("staff.reports.in_dm")}
          </span>
        </div>
        <blockquote className="staff-quote">{tg.content || <span className="muted">{t("staff.reports.no_text")}</span>}</blockquote>
        {!!tg.attachments && <span className="small muted">{t("staff.reports.files", { count: tg.attachments })}</span>}
      </div>
    );
  }
  if (r.target_type === "user") {
    return (
      <div className="staff-target row">
        <UserIcon aria-hidden="true" className="staff-inline-icon" />
        <button className="link" disabled={!canUsers} onClick={() => go({ tab: "users", userId: r.target_id })}>
          @{tg.username}
        </button>
      </div>
    );
  }
  return (
    <div className="staff-target row">
      <ServerIcon aria-hidden="true" className="staff-inline-icon" />
      <button className="link" onClick={() => go({ tab: "servers", serverId: r.target_id })}>
        {tg.name}
      </button>
    </div>
  );
}
