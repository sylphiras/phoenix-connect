"use client";

// A server's Flares (level, perks, who's giving them) and its shop (paid roles and digital extras).

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { followCheckout, money, usePayments, type Checkout } from "@/lib/billing";
import { useT } from "@/lib/i18n";
import { uploadMedia } from "@/lib/settings";
import { has, Perm, type Server, type User } from "@/lib/types";
import { Avatar } from "./Avatar";
import { useMyFlares, type FlareLevel } from "./Billing";
import { Modal } from "./Modal";
import { Check, Flame, Lock } from "lucide-react";

function errText(e: unknown) {
  return e instanceof ApiError || e instanceof Error ? e.message : String(e);
}

interface ServerFlares {
  enabled: boolean;
  count: number;
  level: number;
  level_drops_at: string | null;
  perks: FlareLevel;
  levels: FlareLevel[];
  givers: { user_id: string; count: number; since: string }[];
}

function useServerFlares(server: Server) {
  const [d, setD] = useState<ServerFlares | null>(null);
  const load = () => api<ServerFlares>("GET", `/servers/${server.id}/flares`).then(setD).catch(() => {});
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id, server.flare_count]);
  return { d, load };
}

function perkLines(t: (k: string, v?: Record<string, unknown>) => string, l: FlareLevel, prev?: FlareLevel): string[] {
  const out: string[] = [];
  const more = (k: keyof FlareLevel) => !prev || l[k] !== prev[k];
  if (more("emoji")) out.push(t("billing.flares.perks.emoji", { count: l.emoji }));
  if (more("stickers")) out.push(t("billing.flares.perks.stickers", { count: l.stickers }));
  if (more("sounds")) out.push(t("billing.flares.perks.sounds", { count: l.sounds }));
  if (more("audio_kbps")) out.push(t("billing.flares.perks.audio", { kbps: l.audio_kbps }));
  if (more("upload_mb")) out.push(t("billing.flares.perks.upload", { mb: l.upload_mb }));
  for (const k of ["animated_icon", "invite_splash", "banner", "animated_banner", "role_icons", "vanity_url"] as const) {
    if (l[k] && (!prev || !prev[k])) out.push(t(`billing.flares.perks.${k}`));
  }
  return out;
}

function LevelLadder({ d }: { d: ServerFlares }) {
  const { t, locale } = useT();
  const next = d.levels.find((l) => l.level === d.level + 1);
  return (
    <div className="stack">
      <div className="flare-meter">
        <Flame aria-hidden="true" className="lit" />
        <div className="grow">
          <strong>{d.level > 0 ? t("billing.flares.level", { level: d.level }) : t("billing.flares.level_none")}</strong>
          <span className="muted small block">
            {t("billing.flares.count", { count: d.count })}
            {next ? ` · ${t("billing.flares.next", { count: next.flares - d.count, level: next.level })}` : ` · ${t("billing.flares.max")}`}
          </span>
          <progress max={next?.flares ?? d.count} value={d.count} />
        </div>
      </div>
      {d.level_drops_at && <p className="notice small">{t("billing.flares.grace", { date: new Date(d.level_drops_at).toLocaleDateString(locale) })}</p>}
      <ol className="flare-levels">
        {d.levels.slice(1).map((l, i) => (
          <li key={l.level} className={d.level >= l.level ? "reached" : ""}>
            <strong>
              {d.level >= l.level ? <Check aria-hidden="true" /> : <Lock aria-hidden="true" />} {t("billing.flares.level", { level: l.level })} ·{" "}
              {t("billing.flares.count", { count: l.flares })}
            </strong>
            <ul>
              {perkLines(t, l, d.levels[i]).map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
          </li>
        ))}
      </ol>
    </div>
  );
}

function Givers({ server, d }: { server: Server; d: ServerFlares }) {
  const { t } = useT();
  const [users, setUsers] = useState<Record<string, User>>({});
  useEffect(() => {
    d.givers.forEach((g) => {
      if (users[g.user_id]) return;
      api<User>("GET", `/users/${g.user_id}`)
        .then((u) => setUsers((x) => ({ ...x, [u.id]: u })))
        .catch(() => {});
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [d.givers, server.id]);
  if (d.givers.length === 0) return null;
  return (
    <section className="settings-group-box">
      <h2>{t("billing.flares.givers")}</h2>
      <ul className="settings-list">
        {d.givers.map((g) => {
          const u = users[g.user_id];
          return (
            <li key={g.user_id}>
              <Avatar user={u} size={28} />
              <span className="grow">{u?.display_name ?? u?.username ?? "…"}</span>
              <span className="muted small">
                <Flame className="flare-icon lit" aria-hidden="true" /> {g.count}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Give one of your Flares to this server. */
function GiveFlare({ server, reload }: { server: Server; reload: () => void }) {
  const { t } = useT();
  const { d, load } = useMyFlares();
  const [error, setError] = useState("");
  if (!d) return null;
  const free = d.flares.find((f) => !f.server_id);
  const give = async () => {
    if (!free) return;
    setError("");
    try {
      await api("PUT", `/users/@me/flares/${free.id}`, { server_id: server.id });
      load();
      reload();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <button className="primary" disabled={!free} onClick={give}>
        <Flame aria-hidden="true" /> {t("billing.flares.give_one")}
      </button>
      {!free && <p className="muted small">{t("billing.flares.no_free")}</p>}
      {error && <p className="error">{error}</p>}
    </div>
  );
}

/** Members' view: the level, perks, and a button to give a Flare. */
export function ServerFlaresModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { d, load } = useServerFlares(server);
  return (
    <Modal title={`${t("billing.flares.server_title")} · ${server.name}`} onClose={onClose}>
      {d && (
        <div className="stack">
          {!d.enabled ? (
            <p className="notice small">{t("billing.flares.all_unlocked")}</p>
          ) : (
            <>
              <GiveFlare server={server} reload={load} />
              <LevelLadder d={d} />
              <Givers server={server} d={d} />
            </>
          )}
        </div>
      )}
    </Modal>
  );
}

/** Server settings tab: level and perks, plus the banner and custom invite link they unlock. */
export function FlaresTab({ server }: { server: Server }) {
  const { t } = useT();
  const { d, load } = useServerFlares(server);
  const [vanity, setVanity] = useState(server.vanity_code ?? "");
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  if (!d) return null;
  const save = async (patch: Record<string, unknown>) => {
    setError("");
    setSaved(false);
    try {
      await api("PATCH", `/servers/${server.id}`, patch);
      setSaved(true);
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const pickBanner = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0];
    e.target.value = "";
    if (!f) return;
    try {
      await save({ banner_url: await uploadMedia(f) });
    } catch (err) {
      setError(errText(err));
    }
  };
  return (
    <div className="stack">
      {!d.enabled ? <p className="notice small">{t("billing.flares.all_unlocked")}</p> : <LevelLadder d={d} />}
      <section className="settings-group-box">
        <h2>{t("billing.flares.banner")}</h2>
        {server.banner_url && <div className="server-banner-preview" style={{ backgroundImage: `url("${server.banner_url}")` }} />}
        {d.perks.banner ? (
          <div className="row">
            <label className="button-like">
              {t("billing.flares.banner_upload")}
              <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" onChange={pickBanner} hidden />
            </label>
            {server.banner_url && <button onClick={() => save({ banner_url: "" })}>{t("billing.flares.banner_remove")}</button>}
          </div>
        ) : (
          <p className="muted small">{t("billing.flares.locked", { level: 2 })}</p>
        )}
      </section>
      <section className="settings-group-box">
        <h2>{t("billing.flares.vanity")}</h2>
        {d.perks.vanity_url ? (
          <form
            className="row"
            onSubmit={(e) => {
              e.preventDefault();
              save({ vanity_code: vanity });
            }}
          >
            <span className="muted">/invite/</span>
            <input value={vanity} onChange={(e) => setVanity(e.target.value)} maxLength={32} />
            <button className="primary" type="submit">
              {t("common.actions.save")}
            </button>
          </form>
        ) : (
          <p className="muted small">{t("billing.flares.locked", { level: 3 })}</p>
        )}
        <p className="muted small">{t("billing.flares.vanity_hint")}</p>
      </section>
      {error && <p className="error">{error}</p>}
      {saved && <p className="success">{t("common.settings.saved")}</p>}
      {d.enabled && <Givers server={server} d={d} />}
    </div>
  );
}

// ---------- Server shop ----------

interface Listing {
  id: string;
  seller_id: string;
  kind: "paid_role" | "digital" | "app_premium";
  name: string;
  description: string | null;
  price_cents: number;
  interval: string | null;
  role_id: string | null;
  unlock_text?: string | null;
  active: boolean;
  owned: boolean;
}

interface ListingsData {
  listings: Listing[];
  enabled: boolean;
  platform_cut_percent: number;
  currency: string;
}

function useListings(server: Server) {
  const [d, setD] = useState<ListingsData | null>(null);
  const load = () => api<ListingsData>("GET", `/marketplace?server_id=${server.id}`).then(setD).catch(() => {});
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);
  return { d, load };
}

function price(l: Listing, currency: string, locale: string, t: (k: string, v?: Record<string, unknown>) => string) {
  const p = money(l.price_cents, currency, locale);
  return l.interval ? t("billing.common.per_month", { price: p }) : p;
}

/** Members' view: what the server sells. */
export function ServerShopModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t, locale } = useT();
  const { d, load } = useListings(server);
  const [error, setError] = useState("");
  const buy = async (l: Listing) => {
    setError("");
    try {
      if (followCheckout(await api<Checkout>("POST", `/marketplace/listings/${l.id}/purchase`))) load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <Modal title={`${t("billing.store.title")} · ${server.name}`} onClose={onClose}>
      <div className="stack">
        <p className="muted small">{t("billing.store.member_hint")}</p>
        {error && <p className="error">{error}</p>}
        {d && d.listings.length === 0 && <p className="muted">{t("billing.store.empty")}</p>}
        <ul className="settings-list">
          {d?.listings.map((l) => (
            <li key={l.id} className="listing">
              <span className="grow">
                <strong>{l.name}</strong>
                {l.description && <span className="muted small block">{l.description}</span>}
                {l.owned && l.unlock_text && <span className="listing-unlock block">{l.unlock_text}</span>}
              </span>
              {l.owned ? (
                <span className="success small">{t("billing.store.bought")}</span>
              ) : (
                <button className="primary" onClick={() => buy(l)}>
                  {price(l, d.currency, locale, t)}
                </button>
              )}
            </li>
          ))}
        </ul>
      </div>
    </Modal>
  );
}

/** Server settings tab: create and manage what the server sells. */
export function StoreTab({ server }: { server: Server }) {
  const { t, locale } = useT();
  const payments = usePayments();
  const { d, load } = useListings(server);
  const [kind, setKind] = useState<"paid_role" | "digital">("paid_role");
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [amount, setAmount] = useState("4.99");
  const [monthly, setMonthly] = useState(true);
  const [roleId, setRoleId] = useState("");
  const [unlock, setUnlock] = useState("");
  const [error, setError] = useState("");
  if (!payments?.enabled) return <p className="notice small">{t("billing.common.off")}</p>;
  const roles = server.roles.filter((r) => r.id !== server.id).sort((a, b) => b.position - a.position);
  const canRoles = has(server.permissions, Perm.MANAGE_ROLES);
  const create = async () => {
    setError("");
    try {
      await api("POST", "/marketplace/listings", {
        server_id: server.id,
        kind,
        name,
        description,
        price_cents: Math.round(Number(amount) * 100),
        interval: monthly ? "month" : null,
        role_id: kind === "paid_role" ? roleId : null,
        unlock_text: unlock,
      });
      setName("");
      setDescription("");
      setUnlock("");
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const toggle = async (l: Listing) => {
    try {
      await api("PATCH", `/marketplace/listings/${l.id}`, { active: !l.active });
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack">
      <p className="muted small">{t("billing.store.hint", { percent: d?.platform_cut_percent ?? 15 })}</p>
      <ul className="settings-list">
        {d?.listings.map((l) => (
          <li key={l.id}>
            <span className="grow">
              <strong>{l.name}</strong>
              <span className="muted small block">
                {price(l, d.currency, locale, t)} · {t(`billing.store.kinds.${l.kind}`)}
                {!l.active && ` · ${t("billing.store.paused")}`}
              </span>
            </span>
            <button onClick={() => toggle(l)}>{l.active ? t("billing.store.pause") : t("billing.store.resume")}</button>
          </li>
        ))}
      </ul>
      <section className="settings-group-box">
        <h2>{t("billing.store.new")}</h2>
        <label>
          {t("billing.store.kind")}
          <select value={kind} onChange={(e) => setKind(e.target.value as "paid_role" | "digital")}>
            {canRoles && <option value="paid_role">{t("billing.store.kinds.paid_role")}</option>}
            <option value="digital">{t("billing.store.kinds.digital")}</option>
          </select>
        </label>
        {kind === "paid_role" && (
          <label>
            {t("billing.store.role")}
            <select value={roleId} onChange={(e) => setRoleId(e.target.value)}>
              <option value="">—</option>
              {roles.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <label>
          {t("billing.store.name")}
          <input value={name} maxLength={100} onChange={(e) => setName(e.target.value)} />
        </label>
        <label>
          {t("billing.store.description")}
          <textarea value={description} maxLength={1000} rows={2} onChange={(e) => setDescription(e.target.value)} />
        </label>
        <div className="row">
          <label>
            {t("billing.store.price")}
            <input type="number" min={0.99} step="0.01" value={amount} onChange={(e) => setAmount(e.target.value)} style={{ width: 110 }} />
          </label>
          <label className="row">
            <input type="checkbox" checked={monthly} onChange={(e) => setMonthly(e.target.checked)} /> {t("billing.store.monthly")}
          </label>
        </div>
        <label>
          {t("billing.store.unlock")}
          <textarea value={unlock} maxLength={4000} rows={2} onChange={(e) => setUnlock(e.target.value)} />
        </label>
        {error && <p className="error">{error}</p>}
        <button className="primary" disabled={!name.trim() || (kind === "paid_role" && !roleId)} onClick={create}>
          {t("billing.store.create")}
        </button>
      </section>
    </div>
  );
}
