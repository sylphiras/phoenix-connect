"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useEffect, useState } from "react";
import { api, ApiError, getToken, setToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { Logo } from "./Logo";
import { KeyRound } from "lucide-react";
import { passkeyError, passkeysSupported, signInWithPasskey } from "@/lib/passkeys";

interface Instance {
  name: string;
  registration_open: boolean;
  needs_owner: boolean;
}

export function AuthForm({ mode }: { mode: "login" | "register" }) {
  const { t } = useT();
  const router = useRouter();
  const params = useSearchParams();
  const next = params.get("next") || "/app";
  const [instance, setInstance] = useState<Instance | null>(null);
  const [form, setForm] = useState({ login: "", username: "", display_name: "", email: "", password: "", code: "" });
  const [mfa, setMfa] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (getToken()) router.replace(next);
    api<Instance>("GET", "/instance").then((i) => {
      setInstance(i);
      if (i.needs_owner && mode === "login") router.replace("/register");
    }).catch(() => {});
  }, [router, next, mode]);

  const set = (k: keyof typeof form) => (e: React.ChangeEvent<HTMLInputElement>) => setForm({ ...form, [k]: e.target.value });

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const res =
        mode === "login"
          ? await api<{ token?: string; mfa_required?: boolean }>("POST", "/auth/login", {
              login: form.login,
              password: form.password,
              code: mfa ? form.code : undefined,
            })
          : await api<{ token: string }>("POST", "/auth/register", {
              username: form.username,
              display_name: form.display_name || undefined,
              email: form.email,
              password: form.password,
            });
      if ("mfa_required" in res && res.mfa_required) {
        setMfa(true);
      } else if (res.token) {
        setToken(res.token);
        router.replace(next);
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const [canPasskey, setCanPasskey] = useState(false);
  useEffect(() => setCanPasskey(passkeysSupported()), []);
  const passkey = async () => {
    setBusy(true);
    setError("");
    try {
      const res = await signInWithPasskey();
      if (res?.token) {
        setToken(res.token);
        router.replace(next);
      }
    } catch (err) {
      const msg = err instanceof ApiError ? err.message : passkeyError(err);
      if (msg) setError(msg);
    } finally {
      setBusy(false);
    }
  };

  const owner = mode === "register" && instance?.needs_owner;
  const closed = mode === "register" && instance && !instance.registration_open && !instance.needs_owner;
  const title = owner ? t("common.auth.owner_title") : t(mode === "login" ? "common.auth.login_title" : "common.auth.register_title");

  return (
    <main className="auth">
      <form className="auth-card stack" onSubmit={submit} aria-labelledby="auth-title">
        <div className="auth-logo" aria-hidden="true"><Logo size={56} /></div>
        <h1 id="auth-title">{title}</h1>
        {instance && <p className="muted">{instance.name}</p>}
        {owner && <p className="notice">{t("common.auth.owner_hint")}</p>}
        {closed ? (
          <p className="error">{t("common.auth.registration_closed")}</p>
        ) : mode === "login" ? (
          <>
            <label>
              {t("common.auth.login")}
              <input value={form.login} onChange={set("login")} autoComplete="username" required autoFocus />
            </label>
            <label>
              {t("common.auth.password")}
              <input type="password" value={form.password} onChange={set("password")} autoComplete="current-password" required />
            </label>
            {mfa && (
              <label>
                {t("common.auth.code")}
                <input
                  value={form.code}
                  onChange={set("code")}
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  pattern="[0-9]{6}"
                  required
                  autoFocus
                />
                <small className="muted">{t("common.auth.code_hint")}</small>
              </label>
            )}
          </>
        ) : (
          <>
            <label>
              {t("common.auth.email")}
              <input type="email" value={form.email} onChange={set("email")} autoComplete="email" required autoFocus />
            </label>
            <label>
              {t("common.auth.display_name")}
              <input value={form.display_name} onChange={set("display_name")} maxLength={64} />
            </label>
            <label>
              {t("common.auth.username")}
              <input
                value={form.username}
                onChange={(e) => setForm({ ...form, username: e.target.value.toLowerCase() })}
                autoComplete="username"
                pattern="[a-z0-9_.]{2,32}"
                required
              />
            </label>
            <label>
              {t("common.auth.password")}
              <input type="password" value={form.password} onChange={set("password")} autoComplete="new-password" minLength={8} required />
            </label>
          </>
        )}
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        {!closed && (
          <button className="primary" type="submit" disabled={busy}>
            {t(mode === "login" ? "common.auth.submit_login" : "common.auth.submit_register")}
          </button>
        )}
        {mode === "login" && canPasskey && !mfa && (
          <>
            <div className="auth-or" aria-hidden="true">
              <span>{t("common.auth.or")}</span>
            </div>
            <button type="button" className="passkey-button" onClick={passkey} disabled={busy}>
              <KeyRound aria-hidden="true" /> {t("common.auth.passkey")}
            </button>
          </>
        )}
        {!owner && (
          <p className="muted">
            {mode === "login" ? t("common.auth.need_account") : t("common.auth.have_account")}{" "}
            <Link href={`/${mode === "login" ? "register" : "login"}${next !== "/app" ? `?next=${encodeURIComponent(next)}` : ""}`}>
              {t(mode === "login" ? "common.auth.register_link" : "common.auth.login_link")}
            </Link>
          </p>
        )}
      </form>
    </main>
  );
}
