"use client";

// Phoenix Shop cosmetics: avatar decorations, profile effects, and nameplates, drawn in CSS
// (see app/billing.css) or from an image (the original art in public/cosmetics, or one staff
// upload), plus the Shop itself.

import { useEffect, useMemo, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { followCheckout, money, usePayments, type Checkout } from "@/lib/billing";
import { useT } from "@/lib/i18n";
import { displayName, type Cosmetic, type User } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { Gift } from "lucide-react";

export function AvatarDecoration({ deco }: { deco: Cosmetic }) {
  if (deco.asset_url) {
    // eslint-disable-next-line @next/next/no-img-element
    return <img className="avatar-deco avatar-deco-image" src={deco.asset_url} alt="" aria-hidden="true" />;
  }
  return <span className={`avatar-deco deco-${deco.style}`} aria-hidden="true" />;
}

export function ProfileEffect({ user }: { user: User }) {
  const fx = user.cosmetics?.profile_effect;
  if (!fx) return null;
  if (fx.asset_url) {
    // eslint-disable-next-line @next/next/no-img-element
    return <img className="profile-fx profile-fx-image" src={fx.asset_url} alt="" aria-hidden="true" />;
  }
  return (
    <span className={`profile-fx fx-${fx.style}`} aria-hidden="true">
      {Array.from({ length: 12 }, (_, i) => (
        <i key={i} style={{ "--i": i } as React.CSSProperties} />
      ))}
    </span>
  );
}

/** Class for a member-list or DM row wearing a nameplate. */
export function nameplateClass(user: User | null | undefined): string {
  const n = user?.cosmetics?.nameplate;
  return n ? `nameplate plate-${n.style}` : "";
}

/** Inline style for a nameplate drawn from an image. Pair with nameplateClass. */
export function nameplateStyle(user: User | null | undefined): React.CSSProperties | undefined {
  const url = user?.cosmetics?.nameplate?.asset_url;
  return url ? { backgroundImage: `url("${url.replace(/["\\]/g, "")}")` } : undefined;
}

/** Banner art for the Shop's collections, keyed by collection name. */
const COLLECTION_ART: Record<string, string> = {
  "Phoenix Basics": "phoenix-basics",
  "Phoenix Rising": "phoenix-rising",
  "Night Garden": "night-garden",
  Starfall: "starfall",
  "Ocean Drift": "ocean-drift",
  Critters: "critters",
  Seasons: "seasons",
  Arcade: "arcade",
};

interface ShopItem {
  id: string;
  sku: string;
  name: string;
  description: string | null;
  kind: "avatar_decoration" | "profile_effect" | "nameplate";
  style: string;
  asset_url: string | null;
  price_cents: number;
  collection: string | null;
  available_until: string | null;
  owned: boolean;
  on_sale: boolean;
}

interface ShopData {
  items: ShopItem[];
  equipped: Record<ShopItem["kind"], string | null>;
  payments_enabled: boolean;
  currency: string;
}

const KINDS: ShopItem["kind"][] = ["avatar_decoration", "profile_effect", "nameplate"];
type Filter = "all" | "owned" | "free" | "paid";

function errText(e: unknown) {
  return e instanceof ApiError || e instanceof Error ? e.message : String(e);
}

/** A small preview of an item on the viewer's own avatar or name. */
function ItemPreview({ item, me }: { item: ShopItem; me: User }) {
  const c = { id: item.id, style: item.style, asset_url: item.asset_url };
  if (item.kind === "avatar_decoration") {
    return <Avatar user={{ ...me, cosmetics: { avatar_decoration: c } }} size={64} />;
  }
  if (item.kind === "profile_effect") {
    return (
      <span className="shop-fx-preview">
        <ProfileEffect user={{ ...me, cosmetics: { profile_effect: c } }} />
      </span>
    );
  }
  return (
    <span className={`shop-plate-preview nameplate plate-${item.style}`} style={item.asset_url ? { backgroundImage: `url("${item.asset_url}")` } : undefined}>
      <Avatar user={me} size={24} /> <span className="truncate">{displayName(me)}</span>
    </span>
  );
}

export function ShopSection() {
  const { t, locale } = useT();
  const { state } = useApp();
  const payments = usePayments();
  const [data, setData] = useState<ShopData | null>(null);
  const [error, setError] = useState("");
  const [gifting, setGifting] = useState<ShopItem | null>(null);
  const [kind, setKind] = useState<ShopItem["kind"]>("avatar_decoration");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const load = () =>
    api<ShopData>("GET", "/shop")
      .then(setData)
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
    const on = (e: Event) => {
      const t = (e as CustomEvent).detail?.t;
      if (t === "INVENTORY_UPDATE" || t === "BILLING_UPDATE") load();
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, []);
  const me = state.me;
  if (!me) return null;
  const price = (c: number) => money(c, data?.currency, locale);

  const wear = async (item: ShopItem | null, kind: ShopItem["kind"]) => {
    setError("");
    try {
      await api("PUT", "/users/@me/cosmetics", { kind, item_id: item?.id ?? null });
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const buy = async (item: ShopItem) => {
    setError("");
    try {
      const c = await api<Checkout>("POST", `/shop/items/${item.id}/purchase`, {});
      if (followCheckout(c)) load();
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className="stack">
      <p className="muted small">{t("billing.shop.hint")}</p>
      {payments?.test_mode && <p className="notice small">{t("billing.common.test_mode")}</p>}
      {error && <p className="error">{error}</p>}
      <div className="shop-toolbar">
        <div className="shop-tabs" role="tablist" aria-label={t("billing.shop.title")}>
          {KINDS.map((k) => (
            <button key={k} role="tab" aria-selected={kind === k} className={kind === k ? "active" : ""} onClick={() => setKind(k)}>
              {t(`billing.shop.kinds.${k}`)}
            </button>
          ))}
        </div>
        <input
          type="search"
          className="shop-search"
          placeholder={t("billing.shop.search")}
          aria-label={t("billing.shop.search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <select aria-label={t("billing.shop.filter")} value={filter} onChange={(e) => setFilter(e.target.value as Filter)}>
          {(["all", "owned", "free", "paid"] as Filter[]).map((f) => (
            <option key={f} value={f}>
              {t(`billing.shop.filters.${f}`)}
            </option>
          ))}
        </select>
      </div>
      {(() => {
        const q = query.trim().toLowerCase();
        const items = (data?.items ?? []).filter(
          (i) =>
            i.kind === kind &&
            (!q || `${i.name} ${i.description ?? ""} ${i.collection ?? ""}`.toLowerCase().includes(q)) &&
            (filter === "all" ||
              (filter === "owned" && i.owned) ||
              (filter === "free" && i.price_cents === 0) ||
              (filter === "paid" && i.price_cents > 0)),
        );
        if (data && items.length === 0) return <p className="muted">{t("billing.shop.none")}</p>;
        // Group by collection, keeping the catalog's order.
        const groups: { name: string; items: ShopItem[] }[] = [];
        for (const i of items) {
          const name = i.collection ?? "";
          const g = groups.find((x) => x.name === name);
          if (g) g.items.push(i);
          else groups.push({ name, items: [i] });
        }
        return groups.map((g) => {
          const art = COLLECTION_ART[g.name];
          return (
            <section key={g.name} className="settings-group-box shop-collection-box">
              {g.name && (
                <header className="shop-banner" style={art ? { backgroundImage: `url("/cosmetics/banners/${art}.svg")` } : undefined}>
                  <h2>{g.name}</h2>
                  <span className="small">{t("billing.shop.count", { count: g.items.length })}</span>
                </header>
              )}
              <ul className="shop-grid">
                {g.items.map((item) => {
                  const wearing = data?.equipped[kind] === item.id;
                  return (
                    <li key={item.id} className={`shop-item ${wearing ? "wearing" : ""}`}>
                      <div className="shop-item-preview">
                        <ItemPreview item={item} me={me} />
                      </div>
                      <strong>{item.name}</strong>
                      {item.description && <span className="muted small">{item.description}</span>}
                      {item.available_until && (
                        <span className="muted small">{t("billing.shop.leaving", { date: new Date(item.available_until).toLocaleDateString(locale) })}</span>
                      )}
                      <div className="row shop-item-actions">
                        {item.owned ? (
                          wearing ? (
                            <button onClick={() => wear(null, kind)}>{t("billing.shop.take_off")}</button>
                          ) : (
                            <button className="primary" onClick={() => wear(item, kind)}>
                              {t("billing.shop.wear")}
                            </button>
                          )
                        ) : (
                          <button className="primary" onClick={() => buy(item)}>
                            {t("billing.common.buy_for", { price: price(item.price_cents) })}
                          </button>
                        )}
                        {item.price_cents > 0 && data?.payments_enabled && item.on_sale && (
                          <button className="icon-button" onClick={() => setGifting(item)} aria-label={t("billing.shop.gift_to")} title={t("billing.shop.gift_to")}>
                            <Gift />
                          </button>
                        )}
                      </div>
                      {item.price_cents === 0 && <span className="shop-free small">{t("billing.common.free")}</span>}
                    </li>
                  );
                })}
              </ul>
            </section>
          );
        });
      })()}
      {gifting && (
        <GiftModal
          title={gifting.name}
          priceText={price(gifting.price_cents)}
          onClose={() => setGifting(null)}
          send={(to, note, link) => api<Checkout>("POST", `/shop/items/${gifting.id}/purchase`, { gift_to: to, note, gift_link: link })}
        />
      )}
    </div>
  );
}

/** Pick a friend (or make a link) and a note, then pay. Shared by Shop items and Plus gifts. */
export function GiftModal({
  title,
  priceText,
  onClose,
  send,
}: {
  title: string;
  priceText: string;
  onClose: () => void;
  send: (to: string | null, note: string, link: boolean) => Promise<Checkout>;
}) {
  const { t } = useT();
  const { state } = useApp();
  const friends = useMemo(
    () => Object.values(state.relationships).filter((r) => r.type === 1).map((r) => r.user),
    [state.relationships],
  );
  const [to, setTo] = useState<string>("");
  const [note, setNote] = useState("");
  const [link, setLink] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState(false);
  const go = async () => {
    setError("");
    try {
      const c = await send(link ? null : to, note, link);
      if (followCheckout(c)) setDone(true);
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <Modal title={`${t("billing.common.gift")}: ${title}`} onClose={onClose}>
      <div className="stack">
        {done ? (
          <>
            <p className="success">{t("billing.common.done")}</p>
            <button className="primary" onClick={onClose}>
              {t("billing.common.keep")}
            </button>
          </>
        ) : (
          <>
            <label>
              {t("billing.shop.gift_to")}
              <select value={to} onChange={(e) => setTo(e.target.value)} disabled={link}>
                <option value="">{t("billing.shop.pick_friend")}</option>
                {friends.map((f) => (
                  <option key={f.id} value={f.id}>
                    {displayName(f)}
                  </option>
                ))}
              </select>
            </label>
            <label className="row">
              <input type="checkbox" checked={link} onChange={(e) => setLink(e.target.checked)} /> {t("billing.shop.gift_link")}
            </label>
            <label>
              {t("billing.shop.note")}
              <input value={note} maxLength={200} onChange={(e) => setNote(e.target.value)} />
            </label>
            {error && <p className="error">{error}</p>}
            <button className="primary" disabled={!link && !to} onClick={go}>
              {t("billing.shop.send_gift", { price: priceText })}
            </button>
          </>
        )}
      </div>
    </Modal>
  );
}
