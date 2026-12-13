"use client";

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, displayName, type Server, type User } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { CalendarClock, Gift, Heart, Trash2 } from "lucide-react";

interface Tier {
  id: string;
  name: string;
  description: string | null;
  price_cents: number;
  role_id: string | null;
  position: number;
  active: boolean;
  subscribers?: number;
}

interface Overview {
  tips_enabled: boolean;
  tip_min_cents: number;
  about: string | null;
  tiers: Tier[];
  subscription: { tier_id: string; status: "active" | "canceled"; started_at: string; current_period_end: string | null } | null;
  can_manage: boolean;
  platform_cut_percent: number;
}

interface Checkout {
  payment_id: string;
  url?: string;
  completed: boolean;
}

export function money(cents: number) {
  return (cents / 100).toLocaleString(undefined, { style: "currency", currency: "USD" });
}

function errText(e: unknown) {
  return e instanceof ApiError ? e.message : String((e as Error)?.message ?? e);
}

/** Send the browser to the payment page, or say it's done (test payments). */
function finishCheckout(co: Checkout, done: () => void) {
  if (co.url) window.location.href = co.url;
  else if (co.completed) done();
}

/* ---------- Supporting a server (members) ---------- */

export function SupportButton({ server }: { server: Server }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button className="channel support-button" onClick={() => setOpen(true)}>
        <span className="channel-icon" aria-hidden="true">
          <Heart />
        </span>
        <span className="truncate">{t("creator.support")}</span>
      </button>
      {open && <SupportModal server={server} onClose={() => setOpen(false)} />}
    </>
  );
}

function SupportModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const [ov, setOv] = useState<Overview | null>(null);
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [amount, setAmount] = useState(500);
  const [message, setMessage] = useState("");
  const load = () => api<Overview>("GET", `/servers/${server.id}/creator`).then(setOv).catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);
  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError("");
    setNote("");
    try {
      await fn();
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };
  const subscribe = (tier: Tier) =>
    run(async () => {
      const co = await api<Checkout>("POST", `/servers/${server.id}/creator/tiers/${tier.id}/subscribe`);
      finishCheckout(co, () => {
        setNote(t("creator.subscribed", { tier: tier.name }));
        load();
      });
    });
  const cancel = () =>
    run(async () => {
      if (!confirm(t("creator.cancel_confirm"))) return;
      await api("DELETE", `/servers/${server.id}/creator/subscription`);
      load();
    });
  const tip = (e: React.FormEvent) => {
    e.preventDefault();
    run(async () => {
      const co = await api<Checkout>("POST", `/servers/${server.id}/creator/tips`, { amount_cents: amount, message: message || undefined });
      finishCheckout(co, () => {
        setNote(t("creator.tip_thanks"));
        setMessage("");
      });
    });
  };
  const mine = ov?.subscription;
  return (
    <Modal title={t("creator.support_title", { name: server.name })} onClose={onClose}>
      <div className="stack">
        {!ov && !error && <p className="muted">…</p>}
        {ov?.about && <p>{ov.about}</p>}
        {ov && ov.tiers.length > 0 && (
          <section className="stack">
            <h3>{t("creator.subscriptions")}</h3>
            <ul className="tier-list">
              {ov.tiers.filter((x) => x.active || x.id === mine?.tier_id).map((tier) => {
                const current = mine?.tier_id === tier.id;
                return (
                  <li key={tier.id} className={`tier-card ${current ? "current" : ""}`}>
                    <div className="row">
                      <strong className="grow">{tier.name}</strong>
                      <span className="tier-price">{t("creator.per_month", { price: money(tier.price_cents) })}</span>
                    </div>
                    {tier.description && <p className="muted small">{tier.description}</p>}
                    {current ? (
                      <div className="row">
                        <span className="success small grow">
                          {mine?.status === "canceled"
                            ? t("creator.ends_on", { date: new Date(mine.current_period_end ?? Date.now()).toLocaleDateString() })
                            : t("creator.your_tier")}
                        </span>
                        {mine?.status === "active" && (
                          <button onClick={cancel} disabled={busy}>{t("creator.cancel")}</button>
                        )}
                      </div>
                    ) : (
                      <button className="primary" onClick={() => subscribe(tier)} disabled={busy || mine?.status === "active"}>
                        {t("creator.subscribe")}
                      </button>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        {ov?.tips_enabled && (
          <form className="stack" onSubmit={tip}>
            <h3>{t("creator.tip_jar")}</h3>
            <div className="row tip-presets" role="radiogroup" aria-label={t("creator.amount")}>
              {[300, 500, 1000, 2500].filter((c) => c >= ov.tip_min_cents).map((c) => (
                <button type="button" key={c} role="radio" aria-checked={amount === c} className={amount === c ? "on" : ""} onClick={() => setAmount(c)}>
                  {money(c)}
                </button>
              ))}
              <label className="tip-custom">
                <span className="sr-only">{t("creator.amount")}</span>
                <input
                  type="number"
                  min={ov.tip_min_cents / 100}
                  max={500}
                  step="0.01"
                  value={amount / 100}
                  onChange={(e) => setAmount(Math.round(Number(e.target.value) * 100))}
                  aria-label={t("creator.amount")}
                />
              </label>
            </div>
            <input value={message} onChange={(e) => setMessage(e.target.value)} maxLength={300} placeholder={t("creator.tip_message")} aria-label={t("creator.tip_message")} />
            <button className="primary" type="submit" disabled={busy || amount < ov.tip_min_cents}>
              <Gift aria-hidden="true" /> {t("creator.send_tip", { amount: money(amount) })}
            </button>
          </form>
        )}
        {ov && <p className="muted small">{t("creator.cut_note", { cut: ov.platform_cut_percent })}</p>}
        {note && <p className="success" role="status">{note}</p>}
        {error && <p className="error" role="alert">{error}</p>}
      </div>
    </Modal>
  );
}

/* ---------- Server settings: the creator tab ---------- */

type Section = "dashboard" | "tiers" | "tips" | "drops";

export function CreatorTab({ server }: { server: Server }) {
  const { t } = useT();
  const [section, setSection] = useState<Section>("dashboard");
  return (
    <div className="stack creator-tab">
      <nav className="row creator-sections" role="tablist">
        {(["dashboard", "tiers", "tips", "drops"] as Section[]).map((s) => (
          <button key={s} role="tab" aria-selected={section === s} className={section === s ? "on" : ""} onClick={() => setSection(s)}>
            {t(`creator.sections.${s}`)}
          </button>
        ))}
      </nav>
      {section === "dashboard" && <Dashboard server={server} />}
      {section === "tiers" && <TiersEditor server={server} />}
      {section === "tips" && <TipSettings server={server} />}
      {section === "drops" && <Drops server={server} />}
    </div>
  );
}

interface Dash {
  days: number;
  members: number;
  active_members: number;
  joins: { date: string; count: number }[];
  activity: { date: string; messages: number; chatters: number }[];
  top_channels: { id: string; name: string | null; messages: number }[];
  events: { id: string; name: string; start_at: string; status: number; interested: number }[];
  tiers: { id: string; name: string; price_cents: number; subscribers: number }[];
  monthly_cents: number;
  tips_cents: number;
  tips_count: number;
  recent_tips: { user: User | null; amount_cents: number; message: string | null; created_at: string }[];
  platform_cut_percent: number;
  estimated_net_cents: number;
}

/** Every day in the range, so days with nothing show as zero instead of disappearing. */
function fillDays<T extends { date: string }>(rows: T[], days: number, pick: (r: T | undefined) => number) {
  const out: { date: string; value: number }[] = [];
  const by = new Map(rows.map((r) => [r.date.slice(0, 10), r]));
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(Date.now() - i * 86_400_000).toISOString().slice(0, 10);
    out.push({ date: d, value: pick(by.get(d)) });
  }
  return out;
}

/** A single-series daily bar chart, with a tooltip on each day. */
function DailyBars({ title, data, unit }: { title: string; data: { date: string; value: number }[]; unit: (n: number) => string }) {
  const [hover, setHover] = useState<number | null>(null);
  const max = Math.max(1, ...data.map((d) => d.value));
  const W = 600;
  const H = 120;
  const step = W / data.length;
  const bar = Math.max(2, step - 2);
  const total = data.reduce((s, d) => s + d.value, 0);
  const h = hover !== null ? data[hover] : null;
  return (
    <figure className="dash-chart">
      <figcaption className="row">
        <span className="grow">{title}</span>
        <strong>{h ? `${new Date(h.date).toLocaleDateString(undefined, { month: "short", day: "numeric" })}: ${unit(h.value)}` : unit(total)}</strong>
      </figcaption>
      <svg viewBox={`0 0 ${W} ${H + 1}`} preserveAspectRatio="none" role="img" aria-label={`${title}: ${unit(total)}`} onMouseLeave={() => setHover(null)}>
        <line x1={0} x2={W} y1={H} y2={H} className="dash-axis" />
        {data.map((d, i) => {
          const bh = d.value ? Math.max(2, (d.value / max) * (H - 4)) : 0;
          const x = i * step + (step - bar) / 2;
          return (
            <g key={d.date} onMouseEnter={() => setHover(i)}>
              {/* Hit target: the whole column, bigger than the bar. */}
              <rect x={i * step} y={0} width={step} height={H} fill="transparent" />
              {bh > 0 && <rect x={x} y={H - bh} width={bar} height={bh} rx={Math.min(4, bar / 2)} className={`dash-bar ${hover === i ? "on" : ""}`} />}
            </g>
          );
        })}
      </svg>
    </figure>
  );
}

function Stat({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className="dash-stat">
      <span className="muted small">{label}</span>
      <strong>{value}</strong>
      {hint && <span className="muted small">{hint}</span>}
    </div>
  );
}

function Dashboard({ server }: { server: Server }) {
  const { t } = useT();
  const [days, setDays] = useState(30);
  const [d, setD] = useState<Dash | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    setD(null);
    api<Dash>("GET", `/servers/${server.id}/creator/dashboard?days=${days}`).then(setD).catch((e) => setError(errText(e)));
  }, [server.id, days]);
  const subs = d?.tiers.reduce((s, x) => s + x.subscribers, 0) ?? 0;
  return (
    <div className="stack">
      <div className="row">
        <span className="grow muted small">{t("creator.dash.hint")}</span>
        <select value={days} onChange={(e) => setDays(Number(e.target.value))} aria-label={t("creator.dash.range")}>
          {[7, 30, 90, 365].map((n) => (
            <option key={n} value={n}>{t("creator.dash.last_days", { count: n })}</option>
          ))}
        </select>
      </div>
      {error && <p className="error">{error}</p>}
      {!d && !error && <p className="muted">…</p>}
      {d && (
        <>
          <div className="dash-stats">
            <Stat label={t("creator.dash.members")} value={d.members.toLocaleString()} hint={t("creator.dash.new", { count: d.joins.reduce((s, j) => s + j.count, 0) })} />
            <Stat label={t("creator.dash.active")} value={d.active_members.toLocaleString()} hint={t("creator.dash.active_hint")} />
            <Stat label={t("creator.dash.subscribers")} value={subs.toLocaleString()} hint={t("creator.per_month", { price: money(d.monthly_cents) })} />
            <Stat label={t("creator.dash.tips")} value={money(d.tips_cents)} hint={t("creator.dash.tip_count", { count: d.tips_count })} />
          </div>
          <DailyBars title={t("creator.dash.joins")} data={fillDays(d.joins, d.days, (r) => r?.count ?? 0)} unit={(n) => t("creator.dash.n_joins", { count: n })} />
          <DailyBars title={t("creator.dash.messages")} data={fillDays(d.activity, d.days, (r) => r?.messages ?? 0)} unit={(n) => t("creator.dash.n_messages", { count: n })} />
          <p className="muted small">{t("creator.dash.net", { net: money(d.estimated_net_cents), cut: d.platform_cut_percent })}</p>
          <div className="dash-grid">
            <section>
              <h3>{t("creator.dash.top_channels")}</h3>
              {d.top_channels.length ? (
                <table className="dash-table">
                  <tbody>
                    {d.top_channels.map((c) => (
                      <tr key={c.id}>
                        <td>#{c.name}</td>
                        <td className="num">{c.messages.toLocaleString()}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              ) : (
                <p className="muted small">{t("creator.dash.none")}</p>
              )}
            </section>
            <section>
              <h3>{t("creator.dash.events")}</h3>
              {d.events.length ? (
                <table className="dash-table">
                  <tbody>
                    {d.events.map((e) => (
                      <tr key={e.id}>
                        <td>{e.name} <span className="muted small">{new Date(e.start_at).toLocaleDateString()}</span></td>
                        <td className="num">{t("creator.dash.interested", { count: e.interested })}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              ) : (
                <p className="muted small">{t("creator.dash.none")}</p>
              )}
            </section>
            <section>
              <h3>{t("creator.dash.recent_tips")}</h3>
              {d.recent_tips.length ? (
                <ul className="settings-list">
                  {d.recent_tips.map((tp, i) => (
                    <li key={i}>
                      <Avatar user={tp.user} size={24} />
                      <span className="grow">
                        <strong>{displayName(tp.user)}</strong> {money(tp.amount_cents)}
                        {tp.message && <span className="muted small block">“{tp.message}”</span>}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="muted small">{t("creator.dash.none")}</p>
              )}
            </section>
          </div>
        </>
      )}
    </div>
  );
}

function TiersEditor({ server }: { server: Server }) {
  const { t } = useT();
  const [tiers, setTiers] = useState<Tier[] | null>(null);
  const [error, setError] = useState("");
  const [name, setName] = useState("");
  const [price, setPrice] = useState("5");
  const [description, setDescription] = useState("");
  const [roleMode, setRoleMode] = useState<"new" | "none" | string>("new");
  const load = () => api<Overview>("GET", `/servers/${server.id}/creator`).then((o) => setTiers(o.tiers)).catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);
  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    try {
      await api("POST", `/servers/${server.id}/creator/tiers`, {
        name,
        description: description || undefined,
        price_cents: Math.round(Number(price) * 100),
        create_role: roleMode === "new",
        role_id: roleMode !== "new" && roleMode !== "none" ? roleMode : undefined,
      });
      setName("");
      setDescription("");
      load();
    } catch (err) {
      setError(errText(err));
    }
  };
  const retire = async (tier: Tier) => {
    if (!confirm(t("creator.tiers.retire_confirm", { name: tier.name }))) return;
    await api("DELETE", `/servers/${server.id}/creator/tiers/${tier.id}`).catch((e) => setError(errText(e)));
    load();
  };
  const roles = server.roles.filter((r) => r.id !== server.id);
  return (
    <div className="stack">
      <p className="muted small">{t("creator.tiers.hint")}</p>
      <ul className="tier-list">
        {tiers?.map((tier) => (
          <li key={tier.id} className={`tier-card ${tier.active ? "" : "retired"}`}>
            <div className="row">
              <strong className="grow">{tier.name}</strong>
              <span className="tier-price">{t("creator.per_month", { price: money(tier.price_cents) })}</span>
              {tier.active && (
                <button className="icon-button" onClick={() => retire(tier)} title={t("creator.tiers.retire")} aria-label={t("creator.tiers.retire")}>
                  <Trash2 />
                </button>
              )}
            </div>
            <span className="muted small">
              {t("creator.tiers.subscribers", { count: tier.subscribers ?? 0 })}
              {tier.role_id && ` · @${server.roles.find((r) => r.id === tier.role_id)?.name ?? "?"}`}
              {!tier.active && ` · ${t("creator.tiers.retired")}`}
            </span>
          </li>
        ))}
      </ul>
      <form className="stack" onSubmit={create}>
        <h3>{t("creator.tiers.new")}</h3>
        <div className="row">
          <label className="grow">
            {t("creator.tiers.name")}
            <input value={name} onChange={(e) => setName(e.target.value)} maxLength={64} required />
          </label>
          <label>
            {t("creator.tiers.price")}
            <input type="number" min={1} max={500} step="0.01" value={price} onChange={(e) => setPrice(e.target.value)} required />
          </label>
        </div>
        <label>
          {t("creator.tiers.perks")}
          <textarea value={description} onChange={(e) => setDescription(e.target.value)} maxLength={1000} rows={2} />
        </label>
        <label>
          {t("creator.tiers.role")}
          <select value={roleMode} onChange={(e) => setRoleMode(e.target.value)}>
            <option value="new">{t("creator.tiers.role_new")}</option>
            <option value="none">{t("creator.tiers.role_none")}</option>
            {roles.map((r) => (
              <option key={r.id} value={r.id}>@{r.name}</option>
            ))}
          </select>
        </label>
        <p className="muted small">{t("creator.tiers.role_hint")}</p>
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit">{t("creator.tiers.create")}</button>
      </form>
    </div>
  );
}

function TipSettings({ server }: { server: Server }) {
  const { t } = useT();
  const [ov, setOv] = useState<Overview | null>(null);
  const [about, setAbout] = useState("");
  const [min, setMin] = useState("1");
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    api<Overview>("GET", `/servers/${server.id}/creator`)
      .then((o) => {
        setOv(o);
        setAbout(o.about ?? "");
        setMin(String(o.tip_min_cents / 100));
      })
      .catch((e) => setError(errText(e)));
  }, [server.id]);
  const save = async (patch: Record<string, unknown>) => {
    setError("");
    setSaved(false);
    try {
      setOv(await api<Overview>("PATCH", `/servers/${server.id}/creator`, patch));
      setSaved(true);
    } catch (e) {
      setError(errText(e));
    }
  };
  if (!ov) return error ? <p className="error">{error}</p> : <p className="muted">…</p>;
  return (
    <div className="stack">
      <label className="switch-row">
        <span>
          <span className="switch-label">{t("creator.tips.enable")}</span>
          <span className="switch-hint">{t("creator.tips.hint")}</span>
        </span>
        <input type="checkbox" role="switch" className="switch" checked={ov.tips_enabled} onChange={(e) => save({ tips_enabled: e.target.checked })} />
      </label>
      <label>
        {t("creator.tips.min")}
        <input type="number" min={1} max={500} step="0.01" value={min} onChange={(e) => setMin(e.target.value)} />
      </label>
      <label>
        {t("creator.tips.about")}
        <textarea value={about} onChange={(e) => setAbout(e.target.value)} maxLength={1000} rows={3} />
      </label>
      <div className="row">
        <button className="primary" onClick={() => save({ about, tip_min_cents: Math.round(Number(min) * 100) })}>{t("common.chat.save")}</button>
        {saved && <span className="success small">{t("creator.saved")}</span>}
      </div>
      <p className="muted small">{t("creator.payout_note", { cut: ov.platform_cut_percent })}</p>
      {error && <p className="error" role="alert">{error}</p>}
    </div>
  );
}

interface DropRow {
  id: string;
  title: string;
  content: string;
  channel_id: string;
  publish_at: string;
  early_channel_id: string | null;
  early_hours: number;
  status: number;
}

function localInput(d: Date) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function Drops({ server }: { server: Server }) {
  const { t } = useT();
  const { state } = useApp();
  const live = state.servers[server.id] ?? server;
  const channels = live.channels.filter((c) => c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT);
  const [list, setList] = useState<DropRow[] | null>(null);
  const [error, setError] = useState("");
  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const [channel, setChannel] = useState(channels[0]?.id ?? "");
  const [when, setWhen] = useState(() => localInput(new Date(Date.now() + 86_400_000)));
  const [early, setEarly] = useState("");
  const [hours, setHours] = useState(24);
  const load = () => api<DropRow[]>("GET", `/servers/${server.id}/creator/drops`).then(setList).catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);
  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    try {
      await api("POST", `/servers/${server.id}/creator/drops`, {
        title,
        content,
        channel_id: channel,
        publish_at: new Date(when).toISOString(),
        early_channel_id: early || undefined,
        early_hours: early ? hours : 0,
      });
      setTitle("");
      setContent("");
      load();
    } catch (err) {
      setError(errText(err));
    }
  };
  const cancel = async (d: DropRow) => {
    await api("DELETE", `/servers/${server.id}/creator/drops/${d.id}`).catch((e) => setError(errText(e)));
    load();
  };
  const name = (id: string | null) => `#${live.channels.find((c) => c.id === id)?.name ?? "?"}`;
  const status = (d: DropRow) => (d.status === 2 ? t("creator.drops.published") : d.status === 1 ? t("creator.drops.early_live") : t("creator.drops.scheduled"));
  return (
    <div className="stack">
      <p className="muted small">{t("creator.drops.hint")}</p>
      {list && list.length > 0 && (
        <ul className="settings-list">
          {list.map((d) => (
            <li key={d.id}>
              <CalendarClock aria-hidden="true" />
              <span className="grow">
                <strong>{d.title}</strong>
                <span className="muted small block">
                  {status(d)} · {name(d.channel_id)} · {new Date(d.publish_at).toLocaleString()}
                  {d.early_channel_id && ` · ${t("creator.drops.early_in", { channel: name(d.early_channel_id), hours: d.early_hours })}`}
                </span>
              </span>
              {d.status < 2 && (
                <button className="icon-button" onClick={() => cancel(d)} title={t("creator.drops.cancel")} aria-label={t("creator.drops.cancel")}>
                  <Trash2 />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      <form className="stack" onSubmit={create}>
        <h3>{t("creator.drops.new")}</h3>
        <label>
          {t("creator.drops.title")}
          <input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} required />
        </label>
        <label>
          {t("creator.drops.content")}
          <textarea value={content} onChange={(e) => setContent(e.target.value)} rows={4} required />
        </label>
        <div className="row">
          <label className="grow">
            {t("creator.drops.channel")}
            <select value={channel} onChange={(e) => setChannel(e.target.value)}>
              {channels.map((c) => (
                <option key={c.id} value={c.id}>#{c.name}</option>
              ))}
            </select>
          </label>
          <label>
            {t("creator.drops.when")}
            <input type="datetime-local" value={when} onChange={(e) => setWhen(e.target.value)} required />
          </label>
        </div>
        <div className="row">
          <label className="grow">
            {t("creator.drops.early")}
            <select value={early} onChange={(e) => setEarly(e.target.value)}>
              <option value="">{t("creator.drops.no_early")}</option>
              {channels.filter((c) => c.id !== channel).map((c) => (
                <option key={c.id} value={c.id}>#{c.name}</option>
              ))}
            </select>
          </label>
          {early && (
            <label>
              {t("creator.drops.hours")}
              <input type="number" min={1} max={336} value={hours} onChange={(e) => setHours(Number(e.target.value))} />
            </label>
          )}
        </div>
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit">{t("creator.drops.schedule")}</button>
      </form>
    </div>
  );
}
