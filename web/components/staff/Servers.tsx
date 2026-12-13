"use client";

import { useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ArrowLeft, Compass, EyeOff, Search, Trash2, Users, X } from "lucide-react";
import { ServerIcon } from "../Avatar";
import { AuditList } from "./Audit";
import { Empty, formatDate, formatNumber, PageHeader, useLoad, type AuditEntry, type ReasonRequest, type StaffMe, type StaffServer, type StaffView } from "./shared";

const FILTERS = ["all", "community", "discoverable"] as const;

export function ServersPage({ go }: { go: (v: StaffView) => void }) {
  const { t } = useT();
  const [q, setQ] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<(typeof FILTERS)[number]>("all");
  const [sort, setSort] = useState("newest");
  const params = new URLSearchParams({ filter, sort });
  if (query) params.set("q", query);
  const { data, error } = useLoad<StaffServer[]>(`/staff/servers?${params}`);
  return (
    <>
      <PageHeader title={t("staff.nav.servers")} sub={t("staff.servers.sub")}>
        <select value={sort} onChange={(e) => setSort(e.target.value)} aria-label={t("staff.servers.sort")}>
          <option value="newest">{t("staff.servers.sort_newest")}</option>
          <option value="members">{t("staff.servers.sort_members")}</option>
        </select>
      </PageHeader>
      <form
        className="staff-search"
        onSubmit={(e) => {
          e.preventDefault();
          setQuery(q.trim());
        }}
      >
        <Search aria-hidden="true" />
        <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("staff.servers.search")} aria-label={t("staff.servers.search")} />
        {q && (
          <button type="button" className="icon-button" aria-label={t("staff.common.clear")} onClick={() => { setQ(""); setQuery(""); }}>
            <X />
          </button>
        )}
      </form>
      <div className="staff-chips" role="group" aria-label={t("staff.common.filter")}>
        {FILTERS.map((f) => (
          <button key={f} className={filter === f ? "active" : ""} aria-pressed={filter === f} onClick={() => setFilter(f)}>
            {t(`staff.servers.filter_${f}`)}
          </button>
        ))}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {data && data.length === 0 && <Empty>{t("staff.servers.none")}</Empty>}
      {data && data.length > 0 && (
        <ul className="staff-server-grid">
          {data.map((s) => (
            <li key={s.id}>
              <button className="staff-server-card" onClick={() => go({ tab: "servers", serverId: s.id })}>
                <span className="staff-server-icon"><ServerIcon name={s.name} icon={s.icon_url} size={48} /></span>
                <span className="stack tight truncate">
                  <strong className="truncate">{s.name}</strong>
                  <span className="muted small truncate">{t("staff.servers.by", { owner: s.owner_username })}</span>
                  <span className="row small muted">
                    <Users aria-hidden="true" className="staff-inline-icon" /> {formatNumber(s.member_count)}
                    {s.discoverable && <span className="staff-pill good">{t("staff.servers.in_discovery")}</span>}
                    {s.community && !s.discoverable && <span className="staff-pill">{t("staff.servers.community")}</span>}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

interface ServerDetail {
  server: StaffServer;
  channels: number;
  roles: number;
  messages_7d: number;
  reports: number;
  online: number;
  history: AuditEntry[];
}

export function ServerDetailPage({ me, serverId, go, ask }: { me: StaffMe; serverId: string; go: (v: StaffView) => void; ask: (r: ReasonRequest) => void }) {
  const { t } = useT();
  const { data, error, reload } = useLoad<ServerDetail>(`/staff/servers/${serverId}`);
  const has = (p: string) => me.permissions.includes(p as never);
  if (error) return <p className="error" role="alert">{error}</p>;
  if (!data) return <p className="muted">{t("staff.common.loading")}</p>;
  const s = data.server;
  return (
    <>
      <button className="staff-back" onClick={() => go({ tab: "servers" })}>
        <ArrowLeft aria-hidden="true" /> {t("staff.servers.back")}
      </button>
      <section className="staff-profile">
        <div className="staff-profile-banner" />
        <div className="staff-profile-head">
          <span className="staff-server-icon large"><ServerIcon name={s.name} icon={s.icon_url} size={80} /></span>
          <div className="stack tight">
            <h1>{s.name}</h1>
            <span className="muted">
              {t("staff.servers.owned_by")}{" "}
              <button className="link" onClick={() => go({ tab: "users", userId: s.owner_id })} disabled={!has("view_users")}>
                @{s.owner_username}
              </button>
            </span>
            <span className="row wrap">
              {s.community && <span className="staff-pill">{t("staff.servers.community")}</span>}
              {s.discoverable && <span className="staff-pill good">{t("staff.servers.in_discovery")}</span>}
            </span>
          </div>
        </div>
        {s.description && <p className="staff-description">{s.description}</p>}
        <dl className="staff-facts">
          <div><dt>{t("staff.users.id")}</dt><dd><code>{s.id}</code></dd></div>
          <div><dt>{t("staff.servers.created")}</dt><dd>{formatDate(s.created_at)}</dd></div>
          <div><dt>{t("staff.servers.members")}</dt><dd>{t("staff.servers.members_value", { count: formatNumber(s.member_count), online: formatNumber(data.online) })}</dd></div>
          <div><dt>{t("staff.servers.channels")}</dt><dd>{formatNumber(data.channels)}</dd></div>
          <div><dt>{t("staff.servers.roles")}</dt><dd>{formatNumber(data.roles)}</dd></div>
          <div><dt>{t("staff.servers.messages_7d")}</dt><dd>{formatNumber(data.messages_7d)}</dd></div>
          <div><dt>{t("staff.users.reports")}</dt><dd>{formatNumber(data.reports)}</dd></div>
        </dl>
      </section>
      {(has("manage_discovery") || has("delete_servers")) && (
        <section className="staff-card">
          <h2>{t("staff.users.actions")}</h2>
          <div className="row wrap">
            {has("manage_discovery") && s.discoverable && (
              <button
                onClick={() =>
                  ask({
                    title: t("staff.servers.unlist_title", { name: s.name }),
                    body: t("staff.servers.unlist_body"),
                    confirm: t("staff.servers.unlist"),
                    run: async ({ reason }) => {
                      await api("PATCH", `/staff/servers/${s.id}`, { discoverable: false, reason });
                      reload();
                    },
                  })
                }
              >
                <EyeOff aria-hidden="true" /> {t("staff.servers.unlist")}
              </button>
            )}
            {has("manage_discovery") && s.community && !s.discoverable && (
              <button
                onClick={() =>
                  ask({
                    title: t("staff.servers.list_title", { name: s.name }),
                    body: t("staff.servers.list_body"),
                    confirm: t("staff.servers.list"),
                    run: async ({ reason }) => {
                      await api("PATCH", `/staff/servers/${s.id}`, { discoverable: true, reason });
                      reload();
                    },
                  })
                }
              >
                <Compass aria-hidden="true" /> {t("staff.servers.list")}
              </button>
            )}
            {has("delete_servers") && (
              <button
                className="danger"
                onClick={() =>
                  ask({
                    title: t("staff.servers.delete_title", { name: s.name }),
                    body: t("staff.servers.delete_body", { count: s.member_count }),
                    confirm: t("staff.servers.delete"),
                    danger: true,
                    required: true,
                    run: async ({ reason }) => {
                      await api("DELETE", `/staff/servers/${s.id}`, { reason });
                      go({ tab: "servers" });
                    },
                  })
                }
              >
                <Trash2 aria-hidden="true" /> {t("staff.servers.delete")}
              </button>
            )}
          </div>
        </section>
      )}
      <section className="staff-card">
        <h2>{t("staff.users.history")}</h2>
        <AuditList entries={data.history} go={go} empty={t("staff.servers.no_history")} />
      </section>
    </>
  );
}
