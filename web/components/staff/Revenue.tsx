"use client";

// Staff revenue page: sales, subscriptions, refunds, payout requests, the Shop catalog, and giving perks.

import { useState } from "react";
import { api } from "@/lib/api";
import { money } from "@/lib/billing";
import { useT } from "@/lib/i18n";
import { displayName, type User } from "@/lib/types";
import { Empty, errText, formatDate, formatNumber, PageHeader, useLoad, type StaffMe, type StaffView } from "./shared";

interface Revenue {
  enabled: boolean;
  provider: string;
  currency: string;
  platform_cut_percent: number;
  last_30_days: { kind: string; count: number; cents: number }[];
  platform_fees_30_days_cents: number;
  owed_to_sellers_cents: number;
  active_subscriptions: { kind: string; count: number; quantity: number }[];
  plus_members: number;
  flared_servers: number;
  waiting_payouts: number;
  recent: { id: string; user: User | null; kind: string; title: string; amount_cents: number; status: string; refundable: boolean; created_at: string }[];
}

interface Payout {
  id: string;
  seller: User | null;
  amount_cents: number;
  currency: string;
  status: string;
  note: string | null;
  requested_at: string;
}

interface Item {
  id: string;
  sku: string;
  name: string;
  kind: string;
  style: string;
  price_cents: number;
  collection: string | null;
  active: boolean;
  owners: number;
}

function Tile({ label, value }: { label: string; value: string }) {
  return (
    <div className="staff-tile">
      <span className="staff-tile-label">{label}</span>
      <span className="staff-tile-value">{value}</span>
    </div>
  );
}

export function RevenuePage({ me, go }: { me: StaffMe; go: (v: StaffView) => void }) {
  const { t, locale } = useT();
  const rev = useLoad<Revenue>("/staff/revenue");
  const payouts = useLoad<{ payouts: Payout[] }>("/staff/payouts");
  const items = useLoad<{ items: Item[] }>("/staff/shop/items");
  const [error, setError] = useState("");
  const manage = me.permissions.includes("manage_revenue");
  const d = rev.data;
  if (!d) return rev.error ? <p className="error">{rev.error}</p> : null;
  const m = (c: number) => money(c, d.currency, locale);
  const kindName = (k: string) => t(`billing.staff.kinds.${k}`) || k;

  const run = async (f: () => Promise<unknown>) => {
    setError("");
    try {
      await f();
      rev.reload();
      payouts.reload();
      items.reload();
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className="stack">
      <PageHeader title={t("billing.staff.nav")} sub={d.enabled ? t("billing.staff.provider", { provider: d.provider }) : t("billing.staff.off")} />
      {error && <p className="error">{error}</p>}
      <div className="staff-tiles">
        <Tile label={t("billing.staff.fees")} value={m(d.platform_fees_30_days_cents)} />
        <Tile label={t("billing.staff.owed")} value={m(d.owed_to_sellers_cents)} />
        <Tile label={t("billing.staff.plus_members")} value={formatNumber(d.plus_members)} />
        <Tile label={t("billing.staff.flared_servers")} value={formatNumber(d.flared_servers)} />
      </div>
      <div className="staff-charts">
        <section className="staff-card">
          <h2>{t("billing.staff.last_30")}</h2>
          {d.last_30_days.length === 0 ? (
            <Empty>{t("billing.common.none")}</Empty>
          ) : (
            <dl className="staff-facts">
              {d.last_30_days.map((k) => (
                <div key={k.kind}>
                  <dt>
                    {kindName(k.kind)} ({formatNumber(k.count)})
                  </dt>
                  <dd>{m(k.cents)}</dd>
                </div>
              ))}
            </dl>
          )}
        </section>
        <section className="staff-card">
          <h2>{t("billing.staff.subscriptions")}</h2>
          {d.active_subscriptions.length === 0 ? (
            <Empty>{t("billing.common.none")}</Empty>
          ) : (
            <dl className="staff-facts">
              {d.active_subscriptions.map((k) => (
                <div key={k.kind}>
                  <dt>{kindName(k.kind)}</dt>
                  <dd>{formatNumber(k.kind === "flares" ? k.quantity : k.count)}</dd>
                </div>
              ))}
            </dl>
          )}
        </section>
      </div>

      <section className="staff-card">
        <h2>{t("billing.staff.payouts")}</h2>
        {(payouts.data?.payouts.length ?? 0) === 0 ? (
          <Empty>{t("billing.common.none")}</Empty>
        ) : (
          <ul className="settings-list">
            {payouts.data!.payouts.map((p) => (
              <li key={p.id}>
                <span className="grow">
                  <button className="link" onClick={() => p.seller && go({ tab: "users", userId: p.seller.id })}>
                    {displayName(p.seller)}
                  </button>
                  <span className="muted small block">
                    {formatDate(p.requested_at)} · {t(`billing.earnings.status.${p.status}`)}
                    {p.note && ` · ${p.note}`}
                  </span>
                </span>
                <strong>{money(p.amount_cents, p.currency, locale)}</strong>
                {manage && p.status === "requested" && (
                  <>
                    <button className="primary" onClick={() => run(() => api("POST", `/staff/payouts/${p.id}`, { action: "pay" }))}>
                      {t("billing.staff.pay")}
                    </button>
                    <button className="danger" onClick={() => run(() => api("POST", `/staff/payouts/${p.id}`, { action: "reject" }))}>
                      {t("billing.staff.reject")}
                    </button>
                  </>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="staff-card">
        <h2>{t("billing.staff.recent")}</h2>
        {d.recent.length === 0 ? (
          <Empty>{t("billing.common.none")}</Empty>
        ) : (
          <ul className="settings-list">
            {d.recent.map((p) => (
              <li key={p.id}>
                <span className="grow">
                  {p.title}
                  <span className="muted small block">
                    {p.user && (
                      <button className="link" onClick={() => go({ tab: "users", userId: p.user!.id })}>
                        @{p.user.username}
                      </button>
                    )}{" "}
                    · {formatDate(p.created_at)}
                  </span>
                </span>
                <span className={p.status === "refunded" ? "muted strike" : ""}>{m(p.amount_cents)}</span>
                {manage && p.refundable && (
                  <button
                    onClick={() => {
                      if (window.confirm(t("billing.staff.refund_confirm"))) run(() => api("POST", `/staff/payments/${p.id}/refund`));
                    }}
                  >
                    {t("billing.staff.refund")}
                  </button>
                )}
                {p.status === "refunded" && <span className="muted small">{t("billing.common.refunded")}</span>}
              </li>
            ))}
          </ul>
        )}
      </section>

      <ShopItems items={items.data?.items ?? []} manage={manage} currency={d.currency} run={run} />
      {manage && <GivePerks run={run} />}
    </div>
  );
}

function ShopItems({ items, manage, currency, run }: { items: Item[]; manage: boolean; currency: string; run: (f: () => Promise<unknown>) => void }) {
  const { t, locale } = useT();
  const [name, setName] = useState("");
  const [kind, setKind] = useState("avatar_decoration");
  const [style, setStyle] = useState("ember-ring");
  const [asset, setAsset] = useState("");
  const [price, setPrice] = useState("1.99");
  const [collection, setCollection] = useState("");
  const [until, setUntil] = useState("");
  return (
    <section className="staff-card">
      <h2>{t("billing.staff.items")}</h2>
      <ul className="settings-list">
        {items.map((i) => (
          <li key={i.id}>
            <span className="grow">
              <strong>{i.name}</strong>
              <span className="muted small block">
                {t(`billing.shop.kinds.${i.kind}`)} · {i.price_cents ? money(i.price_cents, currency, locale) : t("billing.common.free")}
                {i.collection && ` · ${i.collection}`} · {t("billing.staff.owners", { count: i.owners })}
              </span>
            </span>
            {manage && (
              <label className="row small">
                <input type="checkbox" checked={i.active} onChange={(e) => run(() => api("PATCH", `/staff/shop/items/${i.id}`, { active: e.target.checked }))} />
                {t("billing.staff.active")}
              </label>
            )}
          </li>
        ))}
      </ul>
      {manage && (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault();
            run(() =>
              api("POST", "/staff/shop/items", {
                name,
                kind,
                style: asset ? "image" : style,
                asset_url: asset || null,
                price_cents: Math.round(Number(price) * 100),
                collection: collection || null,
                available_until: until ? new Date(until).toISOString() : null,
              }),
            );
            setName("");
          }}
        >
          <h3>{t("billing.staff.add_item")}</h3>
          <div className="row wrap">
            <input placeholder={t("billing.store.name")} value={name} onChange={(e) => setName(e.target.value)} required maxLength={80} />
            <select value={kind} onChange={(e) => setKind(e.target.value)}>
              {["avatar_decoration", "profile_effect", "nameplate"].map((k) => (
                <option key={k} value={k}>
                  {t(`billing.shop.kinds.${k}`)}
                </option>
              ))}
            </select>
            <input aria-label={t("billing.staff.style")} placeholder={t("billing.staff.style")} value={style} onChange={(e) => setStyle(e.target.value)} />
            <input aria-label={t("billing.staff.image")} placeholder={t("billing.staff.image")} value={asset} onChange={(e) => setAsset(e.target.value)} />
            <input aria-label={t("billing.store.price")} type="number" min={0} step="0.01" value={price} onChange={(e) => setPrice(e.target.value)} style={{ width: 100 }} />
            <input aria-label={t("billing.staff.collection")} placeholder={t("billing.staff.collection")} value={collection} onChange={(e) => setCollection(e.target.value)} />
            <label className="row small">
              {t("billing.staff.available_until")}
              <input type="date" value={until} onChange={(e) => setUntil(e.target.value)} />
            </label>
          </div>
          <button className="primary" type="submit">
            {t("billing.staff.add_item")}
          </button>
        </form>
      )}
    </section>
  );
}

function GivePerks({ run }: { run: (f: () => Promise<unknown>) => void }) {
  const { t } = useT();
  const [uid, setUid] = useState("");
  const [months, setMonths] = useState("0");
  const [flares, setFlares] = useState("0");
  const [reason, setReason] = useState("");
  return (
    <section className="staff-card">
      <h2>{t("billing.staff.give_perks")}</h2>
      <form
        className="row wrap"
        onSubmit={(e) => {
          e.preventDefault();
          run(() => api("POST", `/staff/users/${uid.trim()}/perks`, { plus_months: Number(months), flares: Number(flares), reason }));
        }}
      >
        <input placeholder={t("billing.staff.user_id")} value={uid} onChange={(e) => setUid(e.target.value)} required />
        <label className="row small">
          {t("billing.staff.plus_months")}
          <input type="number" min={0} max={24} value={months} onChange={(e) => setMonths(e.target.value)} style={{ width: 70 }} />
        </label>
        <label className="row small">
          {t("billing.staff.flares")}
          <input type="number" min={0} max={30} value={flares} onChange={(e) => setFlares(e.target.value)} style={{ width: 70 }} />
        </label>
        <input placeholder={t("billing.staff.reason")} value={reason} onChange={(e) => setReason(e.target.value)} required />
        <button className="primary" type="submit">
          {t("billing.staff.give")}
        </button>
      </form>
    </section>
  );
}
