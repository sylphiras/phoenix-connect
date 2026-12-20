"use client";

import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api, ApiError, setToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { DEFAULTS, hexColor, updateMe, uploadMedia, useSettings } from "@/lib/settings";
import { THEMES, useUi, type Theme } from "@/lib/ui";
import { useVoice } from "@/lib/voice";
import { displayName, type Me, type Session } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { addPasskey, guessDeviceName, passkeyError, passkeysSupported, type Passkey } from "@/lib/passkeys";
import { ProfileCard } from "./Profile";
import { VoiceSettingsPanel } from "./Voice";
import { SoundboardSettings } from "./Expressions";
import { KEYBIND_GROUPS } from "./Shortcuts";
import { ActivitySection, ConnectionsSection } from "./Activity";
import { Gem, Flame, ShoppingBag, Gift, Heart, Wallet } from "lucide-react";
import { usePayments } from "@/lib/billing";
import { DonateSection, EarningsSection, FlaresSection, GiftsSection, PlusSection } from "./Billing";
import { ShopSection } from "./Cosmetics";
import { Accessibility, ArrowLeft, Gamepad2, Link2, Bell, CircleHelp, Globe, IdCard, Keyboard, KeyRound, Laptop, Lock, LogOut, Mic, Palette, ShieldCheck, Smartphone, User, X } from "lucide-react";
import type { LucideIcon } from "lucide-react";

const SECTIONS = {
  user: ["account", "profile", "privacy", "devices", "connections"],
  extras: ["plus", "flares", "shop", "gifts", "donate", "earnings"],
  app: ["appearance", "accessibility", "notifications", "voice", "activity", "keybinds", "language"],
} as const;
type Section = (typeof SECTIONS)["user"][number] | (typeof SECTIONS)["extras"][number] | (typeof SECTIONS)["app"][number];
/** Phoenix extras that only show when this Phoenix server takes payments. */
const PAID_SECTIONS: Section[] = ["plus", "flares", "donate", "earnings"];
const ICONS: Record<Section, LucideIcon> = {
  account: User,
  profile: IdCard,
  privacy: Lock,
  devices: Laptop,
  connections: Link2,
  activity: Gamepad2,
  appearance: Palette,
  accessibility: Accessibility,
  notifications: Bell,
  voice: Mic,
  keybinds: Keyboard,
  language: Globe,
  plus: Gem,
  flares: Flame,
  shop: ShoppingBag,
  gifts: Gift,
  donate: Heart,
  earnings: Wallet,
};

function sectionTitle(t: (k: string) => string, s: Section) {
  return (SECTIONS.extras as readonly string[]).includes(s) ? t(`billing.sections.${s}`) : t(`common.usettings.${s}`);
}

function SectionIcon({ Icon }: { Icon: LucideIcon }) {
  return <Icon className="section-icon" aria-hidden="true" />;
}

function errText(e: unknown) {
  return e instanceof ApiError || e instanceof Error ? e.message : String(e);
}

/** Full-screen user settings, with a section list on the left (or first, on phones). */
export function UserSettings() {
  const { t } = useT();
  const ui = useUi();
  const { logout, state } = useApp();
  const payments = usePayments();
  const section = (ui.settings ?? "account") as Section;
  // On phones the list and the section take turns; this tracks which one shows.
  const [showing, setShowing] = useState(ui.settings !== "account");

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("dialog[open]")) ui.closeSettings();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [ui]);

  const pick = (s: Section) => {
    ui.openSettings(s);
    setShowing(true);
  };

  return (
    <div className={`settings-screen ${showing ? "showing" : ""}`} role="dialog" aria-modal="true" aria-label={t("common.usettings.title")}>
      <nav className="settings-nav" aria-label={t("common.usettings.title")}>
        <div className="settings-nav-inner">
          <div className="settings-nav-top">
            <h2>{t("common.usettings.title")}</h2>
            <button className="icon-button settings-close-phone" onClick={ui.closeSettings} aria-label={t("common.usettings.close")}>
              <X />
            </button>
          </div>
          {(["user", "extras", "app"] as const).map((g) => (
            <div key={g}>
              <h3 className="settings-group">{g === "extras" ? t("billing.group") : t(`common.usettings.group_${g}`)}</h3>
              <ul>
                {(SECTIONS[g] as readonly Section[]).filter((s) => payments?.enabled || !PAID_SECTIONS.includes(s)).map((s) => (
                  <li key={s}>
                    <button className={section === s ? "active" : ""} aria-current={section === s ? "page" : undefined} onClick={() => pick(s)}>
                      <SectionIcon Icon={ICONS[s]} /> {sectionTitle(t, s)}
                    </button>
                  </li>
                ))}
              </ul>
              <hr />
            </div>
          ))}
          {state.me?.staff_rank && (
            <>
              <a className="settings-staff-link" href="/staff">
                <SectionIcon Icon={ShieldCheck} /> {t("staff.open_dashboard")}
              </a>
              <hr />
            </>
          )}
          <button className="danger settings-logout" onClick={logout}>
            <LogOut /> {t("common.nav.log_out")}
          </button>
        </div>
      </nav>
      <section className="settings-content">
        <header className="settings-header">
          <button className="icon-button settings-back" onClick={() => setShowing(false)} aria-label={t("common.usettings.back")}>
            <ArrowLeft />
          </button>
          <h1>{sectionTitle(t, section)}</h1>
          <button className="settings-close" onClick={ui.closeSettings}>
            <span className="sr-only">{t("common.usettings.close")}</span>
            <X aria-hidden="true" />
            <small aria-hidden="true">ESC</small>
          </button>
        </header>
        <div className="settings-body">
          {section === "account" && <AccountSection />}
          {section === "profile" && <ProfileSection />}
          {section === "privacy" && <PrivacySection />}
          {section === "devices" && <DevicesSection />}
          {section === "appearance" && <AppearanceSection />}
          {section === "accessibility" && <AccessibilitySection />}
          {section === "notifications" && <NotificationsSection />}
          {section === "voice" && (
            <>
              <VoiceSettingsPanel />
              <h2 className="settings-subhead">{t("common.soundboard.title")}</h2>
              <SoundboardSettings />
            </>
          )}
          {section === "connections" && <ConnectionsSection />}
          {section === "activity" && <ActivitySection />}
          {section === "keybinds" && <KeybindsSection />}
          {section === "plus" && <PlusSection />}
          {section === "flares" && <FlaresSection />}
          {section === "shop" && <ShopSection />}
          {section === "gifts" && <GiftsSection />}
          {section === "donate" && <DonateSection />}
          {section === "earnings" && <EarningsSection />}
          {section === "language" && <LanguageSection />}
        </div>
      </section>
    </div>
  );
}

function Toggle({ label, hint, checked, onChange }: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="switch-row">
      <span>
        <span className="switch-label">{label}</span>
        {hint && <span className="switch-hint">{hint}</span>}
      </span>
      <input type="checkbox" role="switch" className="switch" checked={checked} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

function Group({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="settings-group-box">
      {title && <h2>{title}</h2>}
      {children}
    </section>
  );
}

/* ---------- My Account ---------- */

function AccountSection() {
  const { t } = useT();
  const { state, dispatch, status, setStatus } = useApp();
  const ui = useUi();
  const me = state.me!;
  const [edit, setEdit] = useState<"username" | "email" | "password" | "delete" | "mfa" | null>(null);
  const [reveal, setReveal] = useState(false);
  const [statusText, setStatusText] = useState(me.status_text ?? "");
  const masked = me.email.replace(/^(.)(.*)(@.*)$/, (_, a, b, c) => a + "•".repeat(Math.min(b.length, 8)) + c);

  return (
    <div className="stack">
      <div className="account-card" style={{ "--profile-accent": hexColor(me.accent_color) ?? "var(--accent)" } as React.CSSProperties}>
        <div className="profile-banner" style={me.banner_url ? { backgroundImage: `url("${me.banner_url}")` } : undefined} />
        <div className="account-head">
          <span className="profile-avatar">
            <Avatar user={me} size={80} status={status === "invisible" ? "offline" : status} />
          </span>
          <strong className="account-name">{displayName(me)}</strong>
          <button className="primary" onClick={() => ui.openSettings("profile")}>
            {t("common.usettings.edit_profile")}
          </button>
        </div>
        <dl className="account-fields">
          <div>
            <dt>{t("common.usettings.display_name")}</dt>
            <dd>{me.display_name || <span className="muted">{t("common.usettings.not_set")}</span>}</dd>
            <dd className="account-edit"><button onClick={() => ui.openSettings("profile")}>{t("common.usettings.edit")}</button></dd>
          </div>
          <div>
            <dt>{t("common.usettings.username")}</dt>
            <dd>{me.username}</dd>
            <dd className="account-edit"><button onClick={() => setEdit("username")}>{t("common.usettings.edit")}</button></dd>
          </div>
          <div>
            <dt>{t("common.usettings.email")}</dt>
            <dd>
              {reveal ? me.email : masked}{" "}
              <button className="link" onClick={() => setReveal(!reveal)}>
                {t(reveal ? "common.usettings.hide" : "common.usettings.reveal")}
              </button>
            </dd>
            <dd className="account-edit"><button onClick={() => setEdit("email")}>{t("common.usettings.edit")}</button></dd>
          </div>
        </dl>
      </div>

      <Group title={t("common.usettings.status")}>
        <div className="status-picker" role="radiogroup" aria-label={t("common.usettings.status")}>
          {["online", "idle", "dnd", "invisible"].map((s) => (
            <button key={s} role="radio" aria-checked={status === s} className={status === s ? "active" : ""} onClick={() => setStatus(s)}>
              <span className={`presence-dot ${s}`} aria-hidden="true" /> {t(`common.status.${s}`)}
            </button>
          ))}
        </div>
        <label>
          {t("common.usettings.custom_status")}
          <div className="row">
            <input value={statusText} maxLength={128} placeholder={t("common.usettings.custom_status_placeholder")} onChange={(e) => setStatusText(e.target.value)} />
            <button className="primary" disabled={statusText === (me.status_text ?? "")} onClick={() => updateMe({ status_text: statusText }, dispatch).catch(() => {})}>
              {t("common.usettings.save")}
            </button>
          </div>
        </label>
      </Group>

      <Group title={t("common.usettings.password_security")}>
        <div className="row wrap">
          <button className="primary" onClick={() => setEdit("password")}>
            {t("common.usettings.change_password")}
          </button>
        </div>
        <h3>{t("common.usettings.mfa")}</h3>
        <p className="muted small">{t(me.mfa_enabled ? "common.usettings.mfa_on" : "common.usettings.mfa_off")}</p>
        <div>
          <button className={me.mfa_enabled ? "danger" : "primary"} onClick={() => setEdit("mfa")}>
            {t(me.mfa_enabled ? "common.usettings.mfa_remove" : "common.usettings.mfa_enable")}
          </button>
        </div>
      </Group>

      <PasskeysGroup />

      <Group title={t("common.usettings.delete_title")}>
        <p className="muted small">{t("common.usettings.delete_hint")}</p>
        <div>
          <button className="danger-solid" onClick={() => setEdit("delete")}>
            {t("common.usettings.delete")}
          </button>
        </div>
      </Group>

      {(edit === "username" || edit === "email" || edit === "password") && <AccountEdit field={edit} onClose={() => setEdit(null)} />}
      {edit === "delete" && <DeleteAccount onClose={() => setEdit(null)} />}
      {edit === "mfa" && <MfaModal enabled={me.mfa_enabled} onClose={() => setEdit(null)} />}
    </div>
  );
}

function PasskeysGroup() {
  const { t } = useT();
  const [keys, setKeys] = useState<Passkey[] | null>(null);
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState("");
  const load = () => api<Passkey[]>("GET", "/users/@me/passkeys").then(setKeys).catch(() => setKeys([]));
  useEffect(() => {
    load();
  }, []);
  const remove = async (k: Passkey) => {
    if (!confirm(t("common.passkeys.remove_confirm", { name: k.name }))) return;
    try {
      await api("DELETE", `/users/@me/passkeys/${k.id}`);
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <Group title={t("common.passkeys.title")}>
      <p className="muted small">{t("common.passkeys.hint")}</p>
      {keys && keys.length > 0 && (
        <ul className="settings-list">
          {keys.map((k) => (
            <li key={k.id}>
              <KeyRound aria-hidden="true" />
              <span className="grow truncate">
                <strong>{k.name}</strong>{" "}
                <span className="muted small">
                  {k.last_used_at
                    ? t("common.passkeys.last_used", { date: new Date(k.last_used_at).toLocaleDateString() })
                    : t("common.passkeys.added", { date: new Date(k.created_at).toLocaleDateString() })}
                </span>
              </span>
              <button className="danger" onClick={() => remove(k)}>
                {t("common.passkeys.remove")}
              </button>
            </li>
          ))}
        </ul>
      )}
      {error && <p className="error small" role="alert">{error}</p>}
      <div>
        {passkeysSupported() ? (
          <button className="primary" onClick={() => setAdding(true)}>
            <KeyRound aria-hidden="true" /> {t("common.passkeys.add")}
          </button>
        ) : (
          <p className="muted small">{t("common.passkeys.unsupported")}</p>
        )}
      </div>
      {adding && (
        <AddPasskeyModal
          onClose={() => setAdding(false)}
          onAdded={() => {
            setAdding(false);
            load();
          }}
        />
      )}
    </Group>
  );
}

function AddPasskeyModal({ onClose, onAdded }: { onClose: () => void; onAdded: () => void }) {
  const { t } = useT();
  const [password, setPassword] = useState("");
  const [name, setName] = useState(() => guessDeviceName());
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      if (await addPasskey(password, name)) onAdded();
    } catch (err) {
      const msg = err instanceof ApiError ? err.message : passkeyError(err);
      if (msg) setError(msg);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal title={t("common.passkeys.add")} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        <p className="muted small">{t("common.passkeys.add_hint")}</p>
        <label>
          {t("common.passkeys.name")}
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={64} required />
        </label>
        <label>
          {t("common.auth.password")}
          <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" required autoFocus />
        </label>
        {error && <p className="error small" role="alert">{error}</p>}
        <div className="row end">
          <button type="button" onClick={onClose}>{t("common.chat.cancel")}</button>
          <button className="primary" disabled={busy}>{t("common.passkeys.continue")}</button>
        </div>
      </form>
    </Modal>
  );
}

function AccountEdit({ field, onClose }: { field: "username" | "email" | "password"; onClose: () => void }) {
  const { t } = useT();
  const { state, dispatch } = useApp();
  const me = state.me!;
  const [value, setValue] = useState(field === "username" ? me.username : field === "email" ? me.email : "");
  const [confirm, setConfirm] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (field === "password" && value !== confirm) return setError(t("common.usettings.password_mismatch"));
    setBusy(true);
    setError("");
    try {
      const body = field === "password" ? { password, new_password: value } : { password, [field]: value };
      const next = await api<Me>("PATCH", "/users/@me/account", body);
      dispatch({ type: "me", me: { ...next, settings: me.settings } });
      onClose();
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal title={t(`common.usettings.change_${field}`)} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        {field === "password" && <p className="muted small">{t("common.usettings.password_hint")}</p>}
        <label>
          {t(field === "password" ? "common.usettings.new_password" : `common.usettings.${field}`)}
          <input
            type={field === "password" ? "password" : field === "email" ? "email" : "text"}
            autoComplete={field === "password" ? "new-password" : field}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            required
            autoFocus
          />
        </label>
        {field === "password" && (
          <label>
            {t("common.usettings.confirm_password")}
            <input type="password" autoComplete="new-password" value={confirm} onChange={(e) => setConfirm(e.target.value)} required />
          </label>
        )}
        <label>
          {t("common.usettings.current_password")}
          <input type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} required />
        </label>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row end">
          <button type="button" onClick={onClose}>
            {t("common.usettings.cancel")}
          </button>
          <button className="primary" disabled={busy}>
            {t("common.usettings.done")}
          </button>
        </div>
      </form>
    </Modal>
  );
}

function DeleteAccount({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api("DELETE", "/users/@me", { password });
      setToken(null);
      localStorage.removeItem("phoenix_view");
      location.href = "/login";
    } catch (err) {
      setError(errText(err));
    }
  };
  return (
    <Modal title={t("common.usettings.delete_title")} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        <p className="warning-box">{t("common.usettings.delete_warning")}</p>
        <label>
          {t("common.usettings.current_password")}
          <input type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} required autoFocus />
        </label>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row end">
          <button type="button" onClick={onClose}>
            {t("common.usettings.cancel")}
          </button>
          <button className="danger-solid">{t("common.usettings.delete")}</button>
        </div>
      </form>
    </Modal>
  );
}

function MfaModal({ enabled, onClose }: { enabled: boolean; onClose: () => void }) {
  const { t } = useT();
  const { state, dispatch } = useApp();
  const [setup, setSetup] = useState<{ secret: string; otpauth_url: string } | null>(null);
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    if (!enabled)
      api<{ secret: string; otpauth_url: string }>("POST", "/auth/mfa/setup")
        .then(setSetup)
        .catch((e) => setError(errText(e)));
  }, [enabled]);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    try {
      await api("POST", enabled ? "/auth/mfa/disable" : "/auth/mfa/enable", { code: code.replace(/\s/g, "") });
      dispatch({ type: "me", me: { ...state.me!, mfa_enabled: !enabled } });
      onClose();
    } catch (err) {
      setError(errText(err));
    }
  };
  return (
    <Modal title={t(enabled ? "common.usettings.mfa_remove" : "common.usettings.mfa_enable")} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        {!enabled && (
          <>
            <p className="muted small">{t("common.usettings.mfa_step1")}</p>
            {setup && (
              <div className="mfa-secret">
                <code>{setup.secret.replace(/(.{4})/g, "$1 ").trim()}</code>
                <a href={setup.otpauth_url}>{t("common.usettings.mfa_open_app")}</a>
              </div>
            )}
            <p className="muted small">{t("common.usettings.mfa_step2")}</p>
          </>
        )}
        <label>
          {t("common.usettings.mfa_code")}
          <input inputMode="numeric" autoComplete="one-time-code" pattern="[0-9 ]{6,7}" value={code} onChange={(e) => setCode(e.target.value)} required autoFocus />
        </label>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row end">
          <button type="button" onClick={onClose}>
            {t("common.usettings.cancel")}
          </button>
          <button className={enabled ? "danger-solid" : "primary"}>{t(enabled ? "common.usettings.mfa_remove" : "common.usettings.mfa_enable")}</button>
        </div>
      </form>
    </Modal>
  );
}

/* ---------- Profiles ---------- */

interface Draft {
  display_name: string;
  pronouns: string;
  bio: string;
  accent_color: number | null;
  avatar_url: string | null;
  banner_url: string | null;
}

function draftOf(me: Me): Draft {
  return {
    display_name: me.display_name ?? "",
    pronouns: me.pronouns ?? "",
    bio: me.bio ?? "",
    accent_color: me.accent_color ?? null,
    avatar_url: me.avatar_url,
    banner_url: me.banner_url,
  };
}

function ProfileSection() {
  const { t } = useT();
  const { state, dispatch } = useApp();
  const me = state.me!;
  const original = useMemo(() => draftOf(me), [me]);
  const [draft, setDraft] = useState<Draft>(original);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const changed = JSON.stringify(draft) !== JSON.stringify(original);
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setDraft((d) => ({ ...d, [k]: v }));

  const pickImage = (k: "avatar_url" | "banner_url") => async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setBusy(k);
    setError("");
    try {
      set(k, await uploadMedia(file));
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(null);
    }
  };

  const save = async () => {
    setError("");
    setBusy("save");
    try {
      await updateMe({ ...draft, avatar_url: draft.avatar_url ?? "", banner_url: draft.banner_url ?? "" }, dispatch);
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(null);
    }
  };

  const preview = { ...me, ...draft, display_name: draft.display_name || null, pronouns: draft.pronouns || null, bio: draft.bio || null };

  return (
    <div className="profile-editor">
      <div className="stack profile-form">
        <label>
          {t("common.usettings.display_name")}
          <input value={draft.display_name} maxLength={64} placeholder={me.username} onChange={(e) => set("display_name", e.target.value)} />
        </label>
        <label>
          {t("common.usettings.pronouns")}
          <input value={draft.pronouns} maxLength={40} placeholder={t("common.usettings.pronouns_placeholder")} onChange={(e) => set("pronouns", e.target.value)} />
        </label>
        <div className="stack tight">
          <span className="label-text">{t("common.usettings.avatar")}</span>
          <div className="row wrap">
            <label className="button-like primary">
              {busy === "avatar_url" ? t("common.usettings.uploading") : t("common.usettings.change_avatar")}
              <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" hidden onChange={pickImage("avatar_url")} />
            </label>
            {draft.avatar_url && (
              <button className="link" onClick={() => set("avatar_url", null)}>
                {t("common.usettings.remove")}
              </button>
            )}
          </div>
        </div>
        <div className="stack tight">
          <span className="label-text">{t("common.usettings.banner")}</span>
          <div className="row wrap">
            <label className="button-like primary">
              {busy === "banner_url" ? t("common.usettings.uploading") : t("common.usettings.change_banner")}
              <input type="file" accept="image/png,image/jpeg,image/gif,image/webp" hidden onChange={pickImage("banner_url")} />
            </label>
            {draft.banner_url && (
              <button className="link" onClick={() => set("banner_url", null)}>
                {t("common.usettings.remove")}
              </button>
            )}
          </div>
        </div>
        <div className="stack tight">
          <span className="label-text">{t("common.usettings.accent")}</span>
          <div className="row">
            <input
              type="color"
              className="color-input"
              aria-label={t("common.usettings.accent")}
              value={hexColor(draft.accent_color) ?? "#ff6a00"}
              onChange={(e) => set("accent_color", parseInt(e.target.value.slice(1), 16))}
            />
            {draft.accent_color != null && (
              <button className="link" onClick={() => set("accent_color", null)}>
                {t("common.usettings.reset")}
              </button>
            )}
          </div>
        </div>
        <label>
          {t("common.usettings.about_me")}
          <textarea rows={5} value={draft.bio} maxLength={512} placeholder={t("common.usettings.about_placeholder")} onChange={(e) => set("bio", e.target.value)} />
          <span className="char-count">{512 - draft.bio.length}</span>
        </label>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
      </div>
      <div className="profile-preview">
        <span className="label-text">{t("common.usettings.preview")}</span>
        <ProfileCard user={preview} status="online" />
      </div>
      {changed && (
        <div className="unsaved-bar" role="status">
          <span>{t("common.usettings.unsaved")}</span>
          <div className="row">
            <button className="link" onClick={() => setDraft(original)}>
              {t("common.usettings.reset")}
            </button>
            <button className="success" onClick={save} disabled={busy === "save"}>
              {t("common.usettings.save_changes")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/* ---------- Privacy & Safety ---------- */

function PrivacySection() {
  const { t } = useT();
  const { state } = useApp();
  const { settings, update } = useSettings();
  const blocked = Object.values(state.relationships).filter((r) => r.type === 2);
  const fr = settings.friend_requests;
  return (
    <div className="stack">
      <Group title={t("common.usettings.dms")}>
        <Toggle
          label={t("common.usettings.dm_from_servers")}
          hint={t("common.usettings.dm_from_servers_hint")}
          checked={settings.dm_from_server_members}
          onChange={(v) => update({ dm_from_server_members: v })}
        />
      </Group>
      <Group title={t("common.usettings.who_can_add")}>
        <Toggle label={t("common.usettings.fr_everyone")} checked={fr.everyone} onChange={(v) => update({ friend_requests: { ...fr, everyone: v } })} />
        <Toggle label={t("common.usettings.fr_friends")} checked={fr.everyone || fr.mutual_friends} onChange={(v) => update({ friend_requests: { ...fr, mutual_friends: v, everyone: false } })} />
        <Toggle label={t("common.usettings.fr_servers")} checked={fr.everyone || fr.mutual_servers} onChange={(v) => update({ friend_requests: { ...fr, mutual_servers: v, everyone: false } })} />
      </Group>
      <Group title={t("common.usettings.blocked", { count: blocked.length })}>
        {blocked.length === 0 ? (
          <p className="muted small">{t("common.usettings.blocked_none")}</p>
        ) : (
          <ul className="settings-list">
            {blocked.map((r) => (
              <li key={r.id}>
                <Avatar user={r.user} size={32} />
                <span className="grow truncate">
                  <strong>{displayName(r.user)}</strong> <span className="muted small">{r.user.username}</span>
                </span>
                <button onClick={() => api("DELETE", `/users/@me/relationships/${r.id}`).catch(() => {})}>{t("common.usettings.unblock")}</button>
              </li>
            ))}
          </ul>
        )}
      </Group>
    </div>
  );
}

/* ---------- Devices ---------- */

function describeAgent(ua: string | null): { name: string; icon: string } {
  if (!ua) return { name: "Unknown device", icon: "unknown" };
  const browser = /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : /curl|node|undici/i.test(ua) ? "Script" : "Browser";
  const os = /iPhone|iPad/.test(ua) ? "iOS" : /Android/.test(ua) ? "Android" : /Windows/.test(ua) ? "Windows" : /Mac OS X/.test(ua) ? "macOS" : /Linux/.test(ua) ? "Linux" : "";
  const phone = /iPhone|Android.*Mobile/.test(ua);
  return { name: os ? `${browser} · ${os}` : browser, icon: phone ? "phone" : "computer" };
}

function DevicesSection() {
  const { t } = useT();
  const [list, setList] = useState<Session[] | null>(null);
  const [error, setError] = useState("");
  const load = () =>
    api<Session[]>("GET", "/users/@me/sessions")
      .then(setList)
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
  }, []);
  const revoke = async (ids: string[]) => {
    for (const id of ids) await api("DELETE", `/users/@me/sessions/${id}`).catch(() => {});
    load();
  };
  const others = (list ?? []).filter((s) => !s.current);
  const row = (s: Session) => {
    const d = describeAgent(s.user_agent);
    return (
      <li key={s.id}>
        <span className="device-icon" aria-hidden="true">
          {d.icon === "phone" ? <Smartphone /> : d.icon === "computer" ? <Laptop /> : <CircleHelp />}
        </span>
        <span className="grow">
          <strong>{d.name}</strong>
          <span className="muted small block">
            {s.current ? t("common.usettings.this_device") : t("common.usettings.last_active", { when: new Date(s.last_used_at).toLocaleString() })}
          </span>
        </span>
        {!s.current && (
          <button className="icon-button" aria-label={t("common.usettings.log_out_device")} title={t("common.usettings.log_out_device")} onClick={() => revoke([s.id])}>
            <X />
          </button>
        )}
      </li>
    );
  };
  return (
    <div className="stack">
      <p className="muted small">{t("common.usettings.devices_hint")}</p>
      {error && <p className="error">{error}</p>}
      <Group title={t("common.usettings.current_device")}>
        <ul className="settings-list">{(list ?? []).filter((s) => s.current).map(row)}</ul>
      </Group>
      {others.length > 0 && (
        <Group title={t("common.usettings.other_devices")}>
          <ul className="settings-list">{others.map(row)}</ul>
          <div>
            <button className="danger" onClick={() => revoke(others.map((s) => s.id))}>
              {t("common.usettings.log_out_all")}
            </button>
          </div>
        </Group>
      )}
    </div>
  );
}

/* ---------- Appearance and accessibility ---------- */

function AppearanceSection() {
  const { t } = useT();
  const ui = useUi();
  const { settings, update } = useSettings();
  const chooseTheme = (th: Theme) => {
    ui.setTheme(th);
    update({ theme: th });
  };
  return (
    <div className="stack">
      <Group title={t("common.usettings.theme")}>
        <div className="theme-tiles" role="radiogroup" aria-label={t("common.usettings.theme")}>
          {THEMES.map((th) => (
            <button key={th} role="radio" aria-checked={ui.theme === th} className={`theme-tile tile-${th} ${ui.theme === th ? "active" : ""}`} onClick={() => chooseTheme(th)}>
              <span className="tile-swatch" aria-hidden="true" />
              {t(`common.theme.${th}`)}
            </button>
          ))}
        </div>
      </Group>
      <Group title={t("common.usettings.message_display")}>
        <div className="radio-cards" role="radiogroup">
          {[false, true].map((c) => (
            <label key={String(c)} className={`radio-card ${settings.compact === c ? "active" : ""}`}>
              <input type="radio" name="display" checked={settings.compact === c} onChange={() => update({ compact: c })} />
              <span>
                <strong>{t(c ? "common.usettings.compact" : "common.usettings.cozy")}</strong>
                <span className="switch-hint">{t(c ? "common.usettings.compact_hint" : "common.usettings.cozy_hint")}</span>
              </span>
            </label>
          ))}
        </div>
      </Group>
      <Group title={t("common.usettings.font_size")}>
        <div className="row">
          <input
            type="range"
            min={12}
            max={20}
            step={1}
            value={settings.font_size}
            aria-label={t("common.usettings.font_size")}
            onChange={(e) => update({ font_size: Number(e.target.value) })}
          />
          <span className="range-value">{settings.font_size}px</span>
          {settings.font_size !== DEFAULTS.font_size && (
            <button className="link" onClick={() => update({ font_size: DEFAULTS.font_size })}>
              {t("common.usettings.reset")}
            </button>
          )}
        </div>
      </Group>
      <Group>
        <Toggle label={t("common.usettings.clock_24h")} checked={settings.time_24h} onChange={(v) => update({ time_24h: v })} />
      </Group>
    </div>
  );
}

function AccessibilitySection() {
  const { t } = useT();
  const { settings, update } = useSettings();
  return (
    <div className="stack">
      <Group>
        <Toggle label={t("common.usettings.reduced_motion")} hint={t("common.usettings.reduced_motion_hint")} checked={settings.reduced_motion} onChange={(v) => update({ reduced_motion: v })} />
        <Toggle label={t("common.usettings.show_embeds")} hint={t("common.usettings.show_embeds_hint")} checked={settings.show_embeds} onChange={(v) => update({ show_embeds: v })} />
      </Group>
    </div>
  );
}

/* ---------- Notifications ---------- */

function NotificationsSection() {
  const { t } = useT();
  const { settings, update } = useSettings();
  const n = settings.notifications;
  const [perm, setPerm] = useState<string>(typeof Notification === "undefined" ? "unsupported" : Notification.permission);
  const setDesktop = async (v: boolean) => {
    if (v && typeof Notification !== "undefined" && Notification.permission !== "granted") {
      const p = await Notification.requestPermission();
      setPerm(p);
      if (p !== "granted") return;
    }
    update({ notifications: { ...n, desktop: v } });
  };
  return (
    <div className="stack">
      <Group>
        <Toggle label={t("common.usettings.desktop_notifications")} hint={t("common.usettings.desktop_hint")} checked={n.desktop && perm === "granted"} onChange={setDesktop} />
        {perm === "denied" && <p className="warning-box small">{t("common.usettings.notifications_blocked")}</p>}
        {perm === "unsupported" && <p className="muted small">{t("common.usettings.notifications_unsupported")}</p>}
        <Toggle label={t("common.usettings.sounds")} checked={n.sounds} onChange={(v) => update({ notifications: { ...n, sounds: v } })} />
        <Toggle label={t("common.usettings.mentions_only")} hint={t("common.usettings.mentions_only_hint")} checked={n.mentions_only} onChange={(v) => update({ notifications: { ...n, mentions_only: v } })} />
      </Group>
    </div>
  );
}

/* ---------- Keybinds ---------- */

function KeybindsSection() {
  const { t } = useT();
  const v = useVoice();
  const mac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
  return (
    <div className="stack">
      <p className="muted small">{t("common.usettings.keybinds_hint")}</p>
      {KEYBIND_GROUPS.map((g) => (
        <section key={g.group}>
          <h2 className="label-text">{t(`common.usettings.kb_group_${g.group}`)}</h2>
          <ul className="keybinds">
            {g.keys.map(([k, keys]) => (
              <li key={k}>
                <span>{t(`common.usettings.kb_${k}`)}</span>
                <span className="keys">
                  {keys.map((x) => (
                    <kbd key={x}>{mac && x === "Ctrl" ? "Cmd" : mac && x === "Alt" ? "Option" : x}</kbd>
                  ))}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <ul className="keybinds">
        {v.settings.pushToTalk && (
          <li>
            <span>{t("common.voice.push_to_talk")}</span>
            <span className="keys">
              <kbd>{v.settings.pushToTalkKey || "—"}</kbd>
            </span>
          </li>
        )}
      </ul>
    </div>
  );
}

/* ---------- Language ---------- */

function LanguageSection() {
  const { t, locale, locales, setLocale } = useT();
  const { update } = useSettings();
  const names = useMemo(() => {
    const out: Record<string, { native: string; local: string }> = {};
    for (const l of locales) {
      try {
        out[l.code] = {
          native: new Intl.DisplayNames([l.code], { type: "language" }).of(l.code) ?? l.code,
          local: new Intl.DisplayNames([locale], { type: "language" }).of(l.code) ?? l.code,
        };
      } catch {
        out[l.code] = { native: l.code, local: l.code };
      }
    }
    return out;
  }, [locales, locale]);
  return (
    <div className="stack">
      <p className="muted small">{t("common.usettings.language_hint")}</p>
      <div className="radio-cards" role="radiogroup">
        {locales.map((l) => (
          <label key={l.code} className={`radio-card ${locale === l.code ? "active" : ""}`}>
            <input
              type="radio"
              name="locale"
              checked={locale === l.code}
              onChange={() => {
                setLocale(l.code);
                update({ locale: l.code });
              }}
            />
            <span className="grow">
              <strong>{names[l.code]?.native}</strong>
            </span>
            <span className="muted small">{names[l.code]?.local}</span>
          </label>
        ))}
      </div>
    </div>
  );
}
