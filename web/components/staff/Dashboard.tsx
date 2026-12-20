"use client";

import { Wallet } from "lucide-react";
import { RevenuePage } from "./Revenue";
import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import { api, ApiError, getToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { LucideIcon } from "lucide-react";
import { Activity, ArrowLeft, BadgeCheck, Flag, LayoutDashboard, Menu, ScrollText, Server, ShieldAlert, ShieldCheck, Users, X } from "lucide-react";
import { Logo } from "../Logo";
import { AuditPage } from "./Audit";
import { OfficialPage } from "./Official";
import { ReportsPage } from "./Reports";
import { ServerDetailPage, ServersPage } from "./Servers";
import { asUser, UserDetailPage, UsersPage } from "./Users";
import { Avatar } from "../Avatar";
import {
  DailyBars,
  Empty,
  errText,
  formatDate,
  formatNumber,
  PageHeader,
  RankPill,
  ReasonModal,
  useLoad,
  type Perm,
  type ReasonRequest,
  type StaffMe,
  type StaffUser,
  type StaffView,
} from "./shared";

const VIEW_KEY = "phoenix_staff_view";

interface NavItem {
  tab: StaffView["tab"];
  icon: LucideIcon;
  /** Shown when the viewer has any of these. Empty means every staff member. */
  perms: Perm[];
}

const NAV: { group: string; items: NavItem[] }[] = [
  { group: "platform", items: [{ tab: "overview", icon: LayoutDashboard, perms: [] }] },
  {
    group: "safety",
    items: [
      { tab: "reports", icon: Flag, perms: ["view_reports"] },
      { tab: "users", icon: Users, perms: ["view_users"] },
      { tab: "servers", icon: Server, perms: ["view_servers"] },
      { tab: "official", icon: BadgeCheck, perms: ["send_official"] },
    ],
  },
  {
    group: "team",
    items: [
      { tab: "team", icon: ShieldCheck, perms: ["view_users", "manage_staff"] },
      { tab: "audit", icon: ScrollText, perms: ["view_audit"] },
      { tab: "system", icon: Activity, perms: ["view_system"] },
      { tab: "revenue", icon: Wallet, perms: ["view_revenue"] },
    ],
  },
];

const allowed = (me: StaffMe, item: NavItem) => item.perms.length === 0 || item.perms.some((p) => me.permissions.includes(p));

export function StaffDashboard() {
  const { t } = useT();
  const router = useRouter();
  const [me, setMe] = useState<StaffMe | null>(null);
  const [denied, setDenied] = useState("");
  const [view, setView] = useState<StaffView>({ tab: "overview" });
  const [ask, setAsk] = useState<ReasonRequest | null>(null);
  const [navOpen, setNavOpen] = useState(false);

  useEffect(() => {
    if (!getToken()) {
      router.replace(`/login?next=${encodeURIComponent("/staff")}`);
      return;
    }
    api<StaffMe>("GET", "/staff/@me")
      .then((m) => {
        setMe(m);
        try {
          const saved = JSON.parse(sessionStorage.getItem(VIEW_KEY) ?? "null") as StaffView | null;
          if (saved?.tab) setView(saved);
        } catch {}
      })
      .catch((e) => {
        if (e instanceof ApiError && e.status === 401) router.replace(`/login?next=${encodeURIComponent("/staff")}`);
        else setDenied(errText(e));
      });
  }, [router]);

  const go = (v: StaffView) => {
    setView(v);
    setNavOpen(false);
    sessionStorage.setItem(VIEW_KEY, JSON.stringify(v));
    document.querySelector(".staff-main")?.scrollTo({ top: 0 });
  };

  if (denied) {
    return (
      <main className="auth">
        <div className="auth-card stack">
          <span className="auth-logo" aria-hidden="true"><ShieldAlert size={44} /></span>
          <h1>{t("staff.denied.title")}</h1>
          <p className="muted">{denied}</p>
          <button className="primary" onClick={() => router.push("/app")}>
            {t("staff.denied.back")}
          </button>
        </div>
      </main>
    );
  }
  if (!me) {
    return (
      <main className="splash" aria-busy="true">
        <span className="splash-logo" aria-hidden="true"><Logo size={64} /></span>
      </main>
    );
  }

  let page: React.ReactNode;
  switch (view.tab) {
    case "reports":
      page = <ReportsPage me={me} go={go} ask={setAsk} />;
      break;
    case "users":
      page = view.userId ? <UserDetailPage key={view.userId} me={me} userId={view.userId} go={go} ask={setAsk} /> : <UsersPage go={go} />;
      break;
    case "servers":
      page = view.serverId ? <ServerDetailPage key={view.serverId} me={me} serverId={view.serverId} go={go} ask={setAsk} /> : <ServersPage go={go} />;
      break;
    case "team":
      page = <TeamPage me={me} go={go} />;
      break;
    case "audit":
      page = <AuditPage go={go} />;
      break;
    case "system":
      page = <SystemPage />;
      break;
    case "official":
      page = <OfficialPage me={me} />;
      break;
    case "revenue":
      page = <RevenuePage me={me} go={go} />;
      break;
    default:
      page = <OverviewPage me={me} go={go} />;
  }

  return (
    <div className={`staff-app ${navOpen ? "nav-open" : ""}`}>
      <nav className="staff-nav" aria-label={t("staff.title")}>
        <div className="staff-brand">
          <Logo size={28} />
          <div className="stack tight">
            <strong>{t("staff.title")}</strong>
            <span className="muted small truncate">{me.instance_name}</span>
          </div>
          <button className="icon-button staff-nav-close" onClick={() => setNavOpen(false)} aria-label={t("staff.common.close")}>
            <X />
          </button>
        </div>
        {NAV.map((g) => {
          const items = g.items.filter((i) => allowed(me, i));
          if (items.length === 0) return null;
          return (
            <div key={g.group}>
              <h2 className="staff-nav-group">{t(`staff.nav.group_${g.group}`)}</h2>
              <ul>
                {items.map(({ tab, icon: Icon }) => (
                  <li key={tab}>
                    <button className={view.tab === tab ? "active" : ""} aria-current={view.tab === tab ? "page" : undefined} onClick={() => go({ tab } as StaffView)}>
                      <Icon aria-hidden="true" /> {t(`staff.nav.${tab}`)}
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
        <div className="staff-nav-foot">
          <span className="row small">
            {t("staff.you_are")} <RankPill rank={me.rank} />
          </span>
          <button onClick={() => router.push("/app")}>
            <ArrowLeft aria-hidden="true" /> {t("staff.back_to_app")}
          </button>
        </div>
      </nav>
      <div className="staff-scrim" aria-hidden="true" onClick={() => setNavOpen(false)} />
      <main className="staff-main">
        <div className="staff-topbar">
          <button className="icon-button" onClick={() => setNavOpen(true)} aria-label={t("staff.common.menu")}>
            <Menu />
          </button>
          <strong>{t(`staff.nav.${view.tab}`)}</strong>
        </div>
        <div className="staff-content">
          {!me.mfa_enabled && (
            <p className="staff-alert warn" role="status">
              <ShieldAlert aria-hidden="true" /> {t("staff.mfa_warning")}
            </p>
          )}
          {page}
        </div>
      </main>
      {ask && <ReasonModal req={ask} onClose={() => setAsk(null)} />}
    </div>
  );
}

interface Stats {
  users: { total: number; new_24h: number; new_7d: number; banned: number; suspended: number; staff: number; online: number };
  servers: { total: number; new_7d: number; discoverable: number };
  messages: { total: number; last_24h: number };
  reports: { open: number; unclaimed: number; resolved_7d: number };
  signups_by_day: { date: string; count: number }[];
  messages_by_day: { date: string; count: number }[];
}

function Tile({ label, value, sub, onClick, tone }: { label: string; value: number; sub?: string; onClick?: () => void; tone?: "warn" }) {
  const body = (
    <>
      <span className="staff-tile-label">{label}</span>
      <span className="staff-tile-value">{formatNumber(value)}</span>
      {sub && <span className="staff-tile-sub muted">{sub}</span>}
    </>
  );
  return onClick ? (
    <button className={`staff-tile ${tone ?? ""}`} onClick={onClick}>
      {body}
    </button>
  ) : (
    <div className={`staff-tile ${tone ?? ""}`}>{body}</div>
  );
}

function OverviewPage({ me, go }: { me: StaffMe; go: (v: StaffView) => void }) {
  const { t } = useT();
  const { data, error } = useLoad<Stats>("/staff/stats");
  const has = (p: Perm) => me.permissions.includes(p);
  return (
    <>
      <PageHeader title={t("staff.nav.overview")} sub={t("staff.overview.sub")} />
      {error && <p className="error" role="alert">{error}</p>}
      {data && (
        <>
          <div className="staff-tiles">
            <Tile label={t("staff.overview.online")} value={data.users.online} sub={t("staff.overview.of_users", { count: formatNumber(data.users.total) })} />
            <Tile
              label={t("staff.overview.open_reports")}
              value={data.reports.open}
              sub={t("staff.overview.unclaimed", { count: data.reports.unclaimed })}
              tone={data.reports.open > 0 ? "warn" : undefined}
              onClick={has("view_reports") ? () => go({ tab: "reports" }) : undefined}
            />
            <Tile label={t("staff.overview.new_users")} value={data.users.new_7d} sub={t("staff.overview.today", { count: data.users.new_24h })} onClick={has("view_users") ? () => go({ tab: "users" }) : undefined} />
            <Tile label={t("staff.overview.servers")} value={data.servers.total} sub={t("staff.overview.this_week", { count: data.servers.new_7d })} onClick={has("view_servers") ? () => go({ tab: "servers" }) : undefined} />
            <Tile label={t("staff.overview.messages")} value={data.messages.last_24h} sub={t("staff.overview.all_time", { count: formatNumber(data.messages.total) })} />
          </div>
          <div className="staff-charts">
            <section className="staff-card">
              <DailyBars label={t("staff.overview.signups_chart")} days={data.signups_by_day} />
            </section>
            <section className="staff-card">
              <DailyBars label={t("staff.overview.messages_chart")} days={data.messages_by_day} />
            </section>
          </div>
          <section className="staff-card">
            <h2>{t("staff.overview.safety")}</h2>
            <dl className="staff-facts">
              <div><dt>{t("staff.overview.banned")}</dt><dd>{formatNumber(data.users.banned)}</dd></div>
              <div><dt>{t("staff.overview.suspended")}</dt><dd>{formatNumber(data.users.suspended)}</dd></div>
              <div><dt>{t("staff.overview.resolved_7d")}</dt><dd>{formatNumber(data.reports.resolved_7d)}</dd></div>
              <div><dt>{t("staff.overview.in_discovery")}</dt><dd>{formatNumber(data.servers.discoverable)}</dd></div>
              <div><dt>{t("staff.overview.staff")}</dt><dd>{formatNumber(data.users.staff)}</dd></div>
            </dl>
          </section>
        </>
      )}
    </>
  );
}

function TeamPage({ me, go }: { me: StaffMe; go: (v: StaffView) => void }) {
  const { t } = useT();
  const { data, error } = useLoad<StaffUser[]>("/staff/team");
  return (
    <>
      <PageHeader title={t("staff.nav.team")} sub={me.permissions.includes("manage_staff") ? t("staff.team.sub_manage") : t("staff.team.sub")} />
      {error && <p className="error" role="alert">{error}</p>}
      {data && data.length === 0 && <Empty>{t("staff.team.none")}</Empty>}
      {data && (
        <ul className="staff-team">
          {data.map((u) => (
            <li key={u.id}>
              <button className="staff-team-card" onClick={() => go({ tab: "users", userId: u.id })} disabled={!me.permissions.includes("view_users")}>
                <Avatar user={asUser(u)} size={40} status={u.online ? "online" : "offline"} />
                <span className="stack tight truncate">
                  <strong className="truncate">{u.display_name ?? u.username}</strong>
                  <span className="muted small truncate">@{u.username}</span>
                </span>
                <span className="stack tight staff-team-meta">
                  <RankPill rank={u.staff_rank} />
                  {!u.mfa_enabled && <span className="staff-pill warn">{t("staff.users.no_2fa")}</span>}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <p className="muted small">{t("staff.team.how_to_add")}</p>
    </>
  );
}

interface System {
  version: string;
  uptime_secs: number;
  instance_name: string;
  public_url: string;
  registration_open: boolean;
  database: { version: string; ping_ms: number };
  gateway: { online_users: number };
  storage: { files: number; bytes: number; max_upload_mb: number };
  features: { voice: boolean; transcription: boolean; live_captions: boolean; embeds: boolean; abuse_hash_lists: number };
  limits: { message_length: number };
}

function bytes(n: number) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

function uptime(secs: number) {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${m}m`;
}

function SystemPage() {
  const { t } = useT();
  const { data, error, reload, loading } = useLoad<System>("/staff/system");
  const onOff = (v: boolean) => <span className={`staff-pill ${v ? "good" : ""}`}>{v ? t("staff.users.on") : t("staff.users.off")}</span>;
  return (
    <>
      <PageHeader title={t("staff.nav.system")} sub={t("staff.system.sub")}>
        <button onClick={reload} disabled={loading}>
          {t("staff.system.refresh")}
        </button>
      </PageHeader>
      {error && <p className="error" role="alert">{error}</p>}
      {data && (
        <>
          <div className="staff-tiles">
            <div className="staff-tile">
              <span className="staff-tile-label">{t("staff.system.status")}</span>
              <span className="staff-tile-value staff-ok">
                <span className="presence-dot online" /> {t("staff.system.healthy")}
              </span>
              <span className="staff-tile-sub muted">{t("staff.system.uptime", { time: uptime(data.uptime_secs) })}</span>
            </div>
            <div className="staff-tile">
              <span className="staff-tile-label">{t("staff.system.db_ping")}</span>
              <span className="staff-tile-value">{data.database.ping_ms} ms</span>
              <span className="staff-tile-sub muted truncate">{data.database.version}</span>
            </div>
            <div className="staff-tile">
              <span className="staff-tile-label">{t("staff.system.connected")}</span>
              <span className="staff-tile-value">{formatNumber(data.gateway.online_users)}</span>
            </div>
            <div className="staff-tile">
              <span className="staff-tile-label">{t("staff.system.storage")}</span>
              <span className="staff-tile-value">{bytes(data.storage.bytes)}</span>
              <span className="staff-tile-sub muted">{t("staff.system.files", { count: formatNumber(data.storage.files) })}</span>
            </div>
          </div>
          <section className="staff-card">
            <h2>{t("staff.system.config")}</h2>
            <dl className="staff-facts">
              <div><dt>{t("staff.system.version")}</dt><dd><code>{data.version}</code></dd></div>
              <div><dt>{t("staff.system.instance")}</dt><dd>{data.instance_name}</dd></div>
              <div><dt>{t("staff.system.public_url")}</dt><dd className="truncate">{data.public_url}</dd></div>
              <div><dt>{t("staff.system.registration")}</dt><dd>{data.registration_open ? t("staff.system.open") : t("staff.system.closed")}</dd></div>
              <div><dt>{t("staff.system.max_upload")}</dt><dd>{data.storage.max_upload_mb} MB</dd></div>
              <div><dt>{t("staff.system.message_length")}</dt><dd>{formatNumber(data.limits.message_length)}</dd></div>
            </dl>
          </section>
          <section className="staff-card">
            <h2>{t("staff.system.features")}</h2>
            <dl className="staff-facts">
              <div><dt>{t("staff.system.voice")}</dt><dd>{onOff(data.features.voice)}</dd></div>
              <div><dt>{t("staff.system.transcription")}</dt><dd>{onOff(data.features.transcription)}</dd></div>
              <div><dt>{t("staff.system.captions")}</dt><dd>{onOff(data.features.live_captions)}</dd></div>
              <div><dt>{t("staff.system.embeds")}</dt><dd>{onOff(data.features.embeds)}</dd></div>
              <div><dt>{t("staff.system.hash_lists")}</dt><dd>{data.features.abuse_hash_lists ? t("staff.system.hashes", { count: formatNumber(data.features.abuse_hash_lists) }) : onOff(false)}</dd></div>
            </dl>
            <p className="muted small">{t("staff.system.config_hint")}</p>
          </section>
        </>
      )}
    </>
  );
}
