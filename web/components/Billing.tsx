"use client";

// Phoenix extras in user settings: Phoenix Plus, donations, Flares, gifts, and earnings.

import { useEffect, useState, type ReactNode } from "react";
import { api, ApiError } from "@/lib/api";
import { followCheckout, money, takeCheckoutReturn, usePayments, type Checkout } from "@/lib/billing";
import { useT } from "@/lib/i18n";
import { displayName, type User } from "@/lib/types";
import { useApp } from "./AppContext";
import { GiftModal } from "./Cosmetics";
import { Check, Flame, Gem, Gift, Heart } from "lucide-react";

function errText(e: unknown) {
  return e instanceof ApiError || e instanceof Error ? e.message : String(e);
}

function Box({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="settings-group-box">
      {title && <h2>{title}</h2>}
      {children}
    </section>
  );
}

/** Re-run `load` when a purchase lands or a gift arrives. */
function useBillingEvents(load: () => void) {
  useEffect(() => {
    const on = (e: Event) => {
      const t = (e as CustomEvent).detail?.t;
      if (["BILLING_UPDATE", "USER_UPDATE", "GIFT_CREATE", "GIFT_UPDATE", "INVENTORY_UPDATE", "ENTITLEMENT_CREATE"].includes(t)) load();
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [load]);
}

interface Billing {
  enabled: boolean;
  test_mode: boolean;
  currency: string;
  prices: {
    plus_monthly_cents: number;
    plus_yearly_cents: number;
    flare_monthly_cents: number;
    plus_flare_discount_percent: number;
    min_donation_cents: number;
  };
  plus_perks: { message_length: number; upload_mb: number; normal_upload_mb: number; large_file_days: number; max_servers: number };
  plus: { active: boolean; until: string | null };
  subscriptions: { id: string; kind: string; quantity: number; amount_cents: number; interval: string; title: string; cancel_at_period_end: boolean; current_period_end: string }[];
  payments: { id: string; kind: string; title: string; amount_cents: number; currency: string; status: string; created_at: string }[];
}

function useBilling() {
  const [b, setB] = useState<Billing | null>(null);
  const [error, setError] = useState("");
  const load = () =>
    api<Billing>("GET", "/billing")
      .then(setB)
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
  }, []);
  useBillingEvents(load);
  return { b, error, setError, load };
}

function Notices({ b }: { b: Billing | null }) {
  const { t } = useT();
  if (!b) return null;
  if (!b.enabled) return <p className="notice small">{t("billing.common.off")}</p>;
  if (b.test_mode) return <p className="notice small">{t("billing.common.test_mode")}</p>;
  return null;
}

/** Shows "thanks" or "cancelled" after coming back from the payment page. */
export function CheckoutReturnNotice() {
  const { t } = useT();
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [gift, setGift] = useState<{ code: string; text: string } | null>(null);
  useEffect(() => {
    // A gift link: /app?gift=<code>
    const q = new URLSearchParams(window.location.search);
    const code = q.get("gift");
    if (code) {
      q.delete("gift");
      const rest = q.toString();
      window.history.replaceState(null, "", window.location.pathname + (rest ? `?${rest}` : ""));
      api<GiftInfo>("GET", `/gifts/${encodeURIComponent(code)}`)
        .then((g) => {
          if (g.status !== "waiting") return setMsg({ ok: false, text: t("billing.gifts.claimed") });
          const what = g.kind === "plus" ? t("billing.gifts.plus_months", { count: g.plus_months ?? 1 }) : g.item?.name ?? "";
          setGift({ code, text: `${t("billing.gifts.new", { name: displayName(g.sender) })} ${what}` });
        })
        .catch((e) => setMsg({ ok: false, text: errText(e) }));
    }
    const r = takeCheckoutReturn();
    if (!r) return;
    if (r.result === "cancelled") {
      setMsg({ ok: false, text: t("billing.common.cancelled") });
      return;
    }
    setMsg({ ok: true, text: t("billing.common.waiting") });
    let tries = 0;
    const poll = async () => {
      tries++;
      try {
        const p = r.payment ? await api<{ status: string }>("GET", `/billing/payments/${r.payment}`) : { status: "paid" };
        if (p.status === "paid") return setMsg({ ok: true, text: t("billing.common.done") });
      } catch {}
      if (tries < 20) setTimeout(poll, 2000);
    };
    poll();
  }, [t]);
  if (gift) {
    return (
      <div className="checkout-toast ok" role="status">
        <Gift aria-hidden="true" />
        <span>{gift.text}</span>
        <button
          className="primary"
          onClick={() =>
            api("POST", `/gifts/${encodeURIComponent(gift.code)}/claim`)
              .then(() => setMsg({ ok: true, text: t("billing.gifts.claimed") }))
              .catch((e) => setMsg({ ok: false, text: errText(e) }))
              .finally(() => setGift(null))
          }
        >
          {t("billing.gifts.claim")}
        </button>
      </div>
    );
  }
  if (!msg) return null;
  return (
    <div className={`checkout-toast ${msg.ok ? "ok" : ""}`} role="status">
      <span>{msg.text}</span>
      <button className="icon-button" onClick={() => setMsg(null)} aria-label="Close">
        ×
      </button>
    </div>
  );
}

function Subscriptions({ b, kinds, reload, onError }: { b: Billing; kinds: string[]; reload: () => void; onError: (s: string) => void }) {
  const { t, locale } = useT();
  const subs = b.subscriptions.filter((s) => kinds.includes(s.kind));
  if (subs.length === 0) return null;
  const set = async (id: string, cancel: boolean) => {
    try {
      await api("POST", `/billing/subscriptions/${id}/cancel`, { cancel });
      reload();
    } catch (e) {
      onError(errText(e));
    }
  };
  return (
    <ul className="settings-list">
      {subs.map((s) => {
        const date = new Date(s.current_period_end).toLocaleDateString(locale);
        return (
          <li key={s.id}>
            <span className="grow">
              <strong>{s.title}</strong>
              <span className="muted small block">
                {money(s.amount_cents, b.currency, locale)} / {s.interval} ·{" "}
                {s.cancel_at_period_end ? t("billing.common.ends", { date }) : t("billing.common.renews", { date })}
              </span>
            </span>
            {s.cancel_at_period_end ? (
              <button onClick={() => set(s.id, false)}>{t("billing.common.resume")}</button>
            ) : (
              <button className="danger" onClick={() => set(s.id, true)}>
                {t("billing.common.cancel_sub")}
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

// ---------- Phoenix Plus ----------

export function PlusSection() {
  const { t, locale } = useT();
  const { b, error, setError, load } = useBilling();
  const [gift, setGift] = useState<1 | 12 | null>(null);
  if (!b) return error ? <p className="error">{error}</p> : null;
  const m = (c: number) => money(c, b.currency, locale);
  const perks = [
    t("billing.plus.perk_messages", { count: b.plus_perks.message_length }),
    t("billing.plus.perk_uploads", { mb: b.plus_perks.upload_mb, normal: b.plus_perks.normal_upload_mb, days: b.plus_perks.large_file_days }),
    t("billing.plus.perk_servers", { count: b.plus_perks.max_servers }),
    t("billing.plus.perk_themes"),
    t("billing.plus.perk_badge"),
    t("billing.plus.perk_flare", { percent: b.prices.plus_flare_discount_percent }),
  ];
  const subscribe = async (interval: "month" | "year") => {
    setError("");
    try {
      if (followCheckout(await api<Checkout>("POST", "/billing/plus", { interval }))) load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <Notices b={b} />
      <div className="plus-hero">
        <Gem aria-hidden="true" />
        <div>
          <h2>{t("billing.plus.title")}</h2>
          <p className="muted">{t("billing.plus.tagline")}</p>
        </div>
      </div>
      {b.plus.active && (
        <p className="success">
          {b.plus.until ? t("billing.plus.active_until", { date: new Date(b.plus.until).toLocaleDateString(locale) }) : t("billing.plus.active")}
        </p>
      )}
      <ul className="plus-perks">
        {perks.map((p) => (
          <li key={p}>
            <Check aria-hidden="true" /> {p}
          </li>
        ))}
      </ul>
      {error && <p className="error">{error}</p>}
      {b.enabled && !b.subscriptions.some((s) => s.kind === "plus" && !s.cancel_at_period_end) && (
        <div className="row wrap">
          <button className="primary" onClick={() => subscribe("month")}>
            {t("billing.plus.monthly")} · {t("billing.common.per_month", { price: m(b.prices.plus_monthly_cents) })}
          </button>
          <button className="primary" onClick={() => subscribe("year")}>
            {t("billing.plus.yearly")} · {t("billing.common.per_year", { price: m(b.prices.plus_yearly_cents) })}
          </button>
        </div>
      )}
      <Subscriptions b={b} kinds={["plus"]} reload={load} onError={setError} />
      {b.enabled && (
        <Box title={t("billing.plus.gift_title")}>
          <p className="muted small">{t("billing.plus.gift_hint")}</p>
          <div className="row wrap">
            <button onClick={() => setGift(1)}>
              <Gift aria-hidden="true" /> {t("billing.plus.gift_month", { price: m(b.prices.plus_monthly_cents) })}
            </button>
            <button onClick={() => setGift(12)}>
              <Gift aria-hidden="true" /> {t("billing.plus.gift_year", { price: m(b.prices.plus_yearly_cents) })}
            </button>
          </div>
        </Box>
      )}
      {gift && (
        <GiftModal
          title={t("billing.gifts.plus_months", { count: gift })}
          priceText={m(gift === 1 ? b.prices.plus_monthly_cents : b.prices.plus_yearly_cents)}
          onClose={() => setGift(null)}
          send={(to, note) => api<Checkout>("POST", "/billing/plus/gift", { gift_to: to, months: gift, note })}
        />
      )}
      {b.payments.length > 0 && (
        <Box title={t("billing.common.history")}>
          <ul className="settings-list">
            {b.payments.map((p) => (
              <li key={p.id}>
                <span className="grow">
                  {p.title}
                  <span className="muted small block">{new Date(p.created_at).toLocaleDateString(locale)}</span>
                </span>
                <span className={p.status === "refunded" ? "muted strike" : ""}>{money(p.amount_cents, p.currency, locale)}</span>
                {p.status === "refunded" && <span className="muted small">{t("billing.common.refunded")}</span>}
              </li>
            ))}
          </ul>
        </Box>
      )}
    </div>
  );
}

// ---------- Donations ----------

export function DonateSection() {
  const { t, locale } = useT();
  const { state } = useApp();
  const { b, error, setError, load } = useBilling();
  const [amount, setAmount] = useState("5");
  const [monthly, setMonthly] = useState(false);
  if (!b) return error ? <p className="error">{error}</p> : null;
  const cents = Math.round(Number(amount) * 100) || 0;
  const supporter = state.me?.badges.some((x) => x.id === "supporter");
  const donate = async () => {
    setError("");
    try {
      if (followCheckout(await api<Checkout>("POST", "/billing/donate", { amount_cents: cents, monthly }))) load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <Notices b={b} />
      <div className="plus-hero">
        <Heart aria-hidden="true" />
        <div>
          <h2>{t("billing.donate.title")}</h2>
          <p className="muted">{t("billing.donate.hint")}</p>
        </div>
      </div>
      {supporter && <p className="success">{t("billing.donate.thanks")}</p>}
      {b.enabled && (
        <>
          <div className="row wrap">
            {["2", "5", "10", "25"].map((a) => (
              <button key={a} className={amount === a ? "primary" : ""} onClick={() => setAmount(a)}>
                {money(Number(a) * 100, b.currency, locale)}
              </button>
            ))}
          </div>
          <label>
            {t("billing.donate.amount")}
            <input type="number" min={b.prices.min_donation_cents / 100} step="0.5" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <label className="row">
            <input type="checkbox" checked={monthly} onChange={(e) => setMonthly(e.target.checked)} /> {t("billing.donate.monthly")}
          </label>
          {cents < b.prices.min_donation_cents && <p className="muted small">{t("billing.donate.min", { price: money(b.prices.min_donation_cents, b.currency, locale) })}</p>}
          {error && <p className="error">{error}</p>}
          <button className="primary" disabled={cents < b.prices.min_donation_cents} onClick={donate}>
            {t("billing.donate.button", { price: money(cents, b.currency, locale) })}
          </button>
          <Subscriptions b={b} kinds={["donation"]} reload={load} onError={setError} />
        </>
      )}
    </div>
  );
}

// ---------- Flares ----------

export interface FlareLevel {
  level: number;
  flares: number;
  emoji: number;
  stickers: number;
  sounds: number;
  audio_kbps: number;
  upload_mb: number;
  animated_icon: boolean;
  invite_splash: boolean;
  banner: boolean;
  animated_banner: boolean;
  role_icons: boolean;
  vanity_url: boolean;
}

interface MyFlares {
  flares: { id: string; source: string; server_id: string | null; applied_at: string | null; movable_at: string | null; subscription_id: string | null }[];
  price_cents: number;
  full_price_cents: number;
  currency: string;
  levels: FlareLevel[];
}

export function useMyFlares() {
  const [d, setD] = useState<MyFlares | null>(null);
  const load = () => api<MyFlares>("GET", "/users/@me/flares").then(setD).catch(() => {});
  useEffect(() => {
    load();
  }, []);
  useBillingEvents(load);
  return { d, load };
}

export function FlaresSection() {
  const { t, locale } = useT();
  const { state } = useApp();
  const payments = usePayments();
  const { d, load } = useMyFlares();
  const { b, load: loadBilling } = useBilling();
  const [qty, setQty] = useState(1);
  const [error, setError] = useState("");
  if (!d || !payments) return null;
  const servers = Object.values(state.servers);
  const discounted = d.price_cents < d.full_price_cents;
  const buy = async () => {
    setError("");
    try {
      if (followCheckout(await api<Checkout>("POST", "/users/@me/flares", { quantity: qty }))) load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const apply = async (id: string, server_id: string | null) => {
    setError("");
    try {
      await api("PUT", `/users/@me/flares/${id}`, { server_id });
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <Notices b={b} />
      <div className="plus-hero">
        <Flame aria-hidden="true" />
        <div>
          <h2>{t("billing.flares.title")}</h2>
          <p className="muted">{t("billing.flares.hint")}</p>
        </div>
      </div>
      {error && <p className="error">{error}</p>}
      {payments.enabled && (
        <Box>
          <p className="muted small">
            {discounted
              ? t("billing.flares.price_plus", { price: money(d.price_cents, d.currency, locale) })
              : t("billing.flares.price", { price: money(d.price_cents, d.currency, locale) })}
          </p>
          <div className="row">
            <label className="row">
              {t("billing.flares.how_many")}
              <input type="number" min={1} max={30} value={qty} onChange={(e) => setQty(Math.max(1, Math.min(30, Number(e.target.value) || 1)))} style={{ width: 72 }} />
            </label>
            <button className="primary" onClick={buy}>
              {t("billing.flares.buy")} · {money(d.price_cents * qty, d.currency, locale)}
            </button>
          </div>
        </Box>
      )}
      {d.flares.length === 0 ? (
        <p className="muted">{t("billing.flares.none")}</p>
      ) : (
        <ul className="settings-list">
          {d.flares.map((f) => {
            const locked = f.movable_at && new Date(f.movable_at).getTime() > Date.now();
            const srv = f.server_id ? state.servers[f.server_id] : null;
            return (
              <li key={f.id}>
                <Flame className={`flare-icon ${f.server_id ? "lit" : ""}`} aria-hidden="true" />
                <span className="grow">
                  <strong>{srv?.name ?? (f.server_id ? "…" : t("billing.flares.unused"))}</strong>
                  <span className="muted small block">
                    {[
                      f.source === "plus" ? t("billing.flares.from_plus") : f.source === "staff" ? t("billing.flares.from_staff") : "",
                      locked ? t("billing.flares.move_on", { date: new Date(f.movable_at!).toLocaleDateString(locale) }) : "",
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                </span>
                <select
                  aria-label={t("billing.flares.give_to")}
                  value={f.server_id ?? ""}
                  disabled={!!locked}
                  onChange={(e) => apply(f.id, e.target.value || null)}
                >
                  <option value="">{f.server_id ? t("billing.flares.take_back") : t("billing.flares.give_to")}</option>
                  {servers.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                </select>
              </li>
            );
          })}
        </ul>
      )}
      {b && <Subscriptions b={b} kinds={["flares"]} reload={() => (loadBilling(), load())} onError={setError} />}
    </div>
  );
}

// ---------- Gifts ----------

interface GiftInfo {
  id: string;
  code: string;
  sender: User | null;
  recipient_id: string | null;
  kind: "shop_item" | "plus";
  item: { name: string } | null;
  plus_months: number | null;
  note: string | null;
  status: string;
  created_at: string;
}

export function GiftsSection() {
  const { t, locale } = useT();
  const [d, setD] = useState<{ received: GiftInfo[]; sent: GiftInfo[] } | null>(null);
  const [error, setError] = useState("");
  const [code, setCode] = useState("");
  const [copied, setCopied] = useState("");
  const load = () =>
    api<{ received: GiftInfo[]; sent: GiftInfo[] }>("GET", "/users/@me/gifts")
      .then(setD)
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
  }, []);
  useBillingEvents(load);
  const what = (g: GiftInfo) => (g.kind === "plus" ? t("billing.gifts.plus_months", { count: g.plus_months ?? 1 }) : g.item?.name ?? "");
  const claim = async (c: string) => {
    setError("");
    try {
      await api("POST", `/gifts/${encodeURIComponent(c)}/claim`);
      setCode("");
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const linkOf = (g: GiftInfo) => `${window.location.origin}/app?gift=${g.code}`;
  return (
    <div className="stack">
      {error && <p className="error">{error}</p>}
      <Box title={t("billing.gifts.received")}>
        {(d?.received.length ?? 0) === 0 ? (
          <p className="muted">{t("billing.common.none")}</p>
        ) : (
          <ul className="settings-list">
            {d!.received.map((g) => (
              <li key={g.id}>
                <Gift aria-hidden="true" />
                <span className="grow">
                  <strong>{what(g)}</strong>
                  <span className="muted small block">
                    {t("billing.gifts.from", { name: displayName(g.sender) })}
                    {g.note && ` · “${g.note}”`}
                  </span>
                </span>
                <button className="primary" onClick={() => claim(g.code)}>
                  {t("billing.gifts.claim")}
                </button>
              </li>
            ))}
          </ul>
        )}
      </Box>
      <Box>
        <label>
          {t("billing.gifts.redeem")}
          <div className="row">
            <input value={code} onChange={(e) => setCode(e.target.value)} />
            <button disabled={!code.trim()} onClick={() => claim(code.trim().replace(/.*gift=/, ""))}>
              {t("billing.gifts.redeem_button")}
            </button>
          </div>
        </label>
      </Box>
      {(d?.sent.length ?? 0) > 0 && (
        <Box title={t("billing.gifts.sent")}>
          <ul className="settings-list">
            {d!.sent.map((g) => (
              <li key={g.id}>
                <span className="grow">
                  <strong>{what(g)}</strong>
                  <span className="muted small block">
                    {new Date(g.created_at).toLocaleDateString(locale)} · {g.status === "claimed" ? t("billing.gifts.claimed") : t("billing.gifts.waiting")}
                  </span>
                </span>
                {g.status === "waiting" && !g.recipient_id && (
                  <button
                    onClick={() => {
                      navigator.clipboard?.writeText(linkOf(g));
                      setCopied(g.id);
                    }}
                  >
                    {copied === g.id ? t("billing.gifts.copied") : t("billing.gifts.copy_link")}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </Box>
      )}
    </div>
  );
}

// ---------- Earnings ----------

interface Earnings {
  pending_cents: number;
  available_cents: number;
  lifetime_cents: number;
  currency: string;
  platform_cut_percent: number;
  hold_days: number;
  min_payout_cents: number;
  payout_account: { ready: boolean } | null;
  recent: { id: string; kind: string; description: string; gross_cents: number; net_cents: number; created_at: string }[];
  payouts: { id: string; amount_cents: number; status: string; requested_at: string }[];
}

export function EarningsSection() {
  const { t, locale } = useT();
  const [d, setD] = useState<Earnings | null>(null);
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const load = () =>
    api<Earnings>("GET", "/users/@me/earnings")
      .then(setD)
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
  }, []);
  if (!d) return error ? <p className="error">{error}</p> : null;
  const m = (c: number) => money(c, d.currency, locale);
  const setup = async () => {
    setError("");
    try {
      const r = await api<{ ready: boolean; url?: string }>("POST", "/users/@me/payout-account");
      if (r.url) window.location.assign(r.url);
      else load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const request = async () => {
    setError("");
    try {
      await api("POST", "/users/@me/payouts");
      setNote(t("billing.earnings.requested"));
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <p className="muted small">{t("billing.earnings.hint", { percent: d.platform_cut_percent, days: d.hold_days })}</p>
      <div className="earnings-tiles">
        <div>
          <span className="muted small">{t("billing.earnings.available")}</span>
          <strong>{m(d.available_cents)}</strong>
        </div>
        <div>
          <span className="muted small">{t("billing.earnings.pending")}</span>
          <strong>{m(d.pending_cents)}</strong>
        </div>
        <div>
          <span className="muted small">{t("billing.earnings.lifetime")}</span>
          <strong>{m(d.lifetime_cents)}</strong>
        </div>
      </div>
      {error && <p className="error">{error}</p>}
      {note && <p className="success">{note}</p>}
      <Box>
        {d.payout_account?.ready ? (
          <p className="success">{t("billing.earnings.ready")}</p>
        ) : (
          <>
            <p className="muted small">{t("billing.earnings.setup_hint")}</p>
            <button onClick={setup}>{t("billing.earnings.setup")}</button>
          </>
        )}
        <div className="row">
          <button className="primary" disabled={!d.payout_account?.ready || d.available_cents < d.min_payout_cents} onClick={request}>
            {t("billing.earnings.request")}
          </button>
          <span className="muted small">{t("billing.earnings.min", { price: m(d.min_payout_cents) })}</span>
        </div>
      </Box>
      {d.recent.length > 0 && (
        <Box title={t("billing.earnings.recent")}>
          <ul className="settings-list">
            {d.recent.map((r) => (
              <li key={r.id}>
                <span className="grow">
                  {r.description}
                  <span className="muted small block">{new Date(r.created_at).toLocaleDateString(locale)}</span>
                </span>
                <span className={r.net_cents < 0 ? "error" : ""}>{m(r.net_cents)}</span>
              </li>
            ))}
          </ul>
        </Box>
      )}
      {d.payouts.length > 0 && (
        <Box title={t("billing.earnings.payouts")}>
          <ul className="settings-list">
            {d.payouts.map((p) => (
              <li key={p.id}>
                <span className="grow">{new Date(p.requested_at).toLocaleDateString(locale)}</span>
                <strong>{m(p.amount_cents)}</strong>
                <span className="muted small">{t(`billing.earnings.status.${p.status}`)}</span>
              </li>
            ))}
          </ul>
        </Box>
      )}
    </div>
  );
}
