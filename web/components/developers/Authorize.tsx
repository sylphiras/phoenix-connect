"use client";

import { useEffect, useState } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { api, ApiError, getToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { AppInfo } from "@/lib/types";
import { PERM_GROUPS } from "../ServerAdmin";
import { Avatar } from "../Avatar";
import { Logo } from "../Logo";
import { Check, CircleCheck } from "lucide-react";

interface Info {
  application: AppInfo;
  scopes: string[];
  permissions: string;
  servers: { id: string; name: string; icon_url: string | null; permissions: string; installed: boolean }[];
  integration_type: 0 | 1;
  needs_server: boolean;
  sign_in: boolean;
  redirect_uri: string | null;
  installed_for_me: boolean;
}

/** Scopes that share something about you with the app. */
const SCOPE_KEYS: Record<string, string> = {
  identify: "scope_identify",
  email: "scope_email",
  guilds: "scope_guilds",
};

/** The page app links open: add the app to a server or to your account, and/or sign in to it. */
export function AuthorizeApp() {
  const { t } = useT();
  const params = useSearchParams();
  const router = useRouter();
  const [info, setInfo] = useState<Info | null>(null);
  const [server, setServer] = useState("");
  const [error, setError] = useState("");
  const [done, setDone] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const query = params.toString();

  useEffect(() => {
    if (!getToken()) {
      router.replace(`/login?next=${encodeURIComponent(`/oauth2/authorize?${query}`)}`);
      return;
    }
    api<Info>("GET", `/oauth2/authorize?${query}`)
      .then((i) => {
        setInfo(i);
        const pre = params.get("guild_id") ?? params.get("server_id");
        if (pre && i.servers.some((s) => s.id === pre)) setServer(pre);
      })
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  }, [query, router, params]);

  const asked = BigInt(info?.permissions ?? "0");
  const perms = PERM_GROUPS.flatMap((g) => g.perms).filter(([, n]) => (asked & (1n << BigInt(n))) !== 0n);

  const authorize = async () => {
    if (!info || (info.needs_server && !server)) return;
    setBusy(true);
    setError("");
    try {
      const r = await api<{ location?: string }>("POST", "/oauth2/authorize", {
        client_id: info.application.id,
        scope: info.scopes.join(" "),
        permissions: info.permissions,
        server_id: info.needs_server ? server : undefined,
        integration_type: info.integration_type,
        response_type: params.get("response_type") ?? undefined,
        redirect_uri: params.get("redirect_uri") ?? undefined,
        state: params.get("state") ?? undefined,
        code_challenge: params.get("code_challenge") ?? undefined,
        code_challenge_method: params.get("code_challenge_method") ?? undefined,
      });
      // Sign-in: back to the app (the server checked this is one of its saved links).
      if (r.location) {
        window.location.assign(r.location);
        return;
      }
      setDone(server || "me");
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="auth authorize-page">
      <div className="auth-card stack">
        <div className="authorize-head">
          <Logo size={40} />
          <span className="authorize-link" aria-hidden="true">
            · · ·
          </span>
          <Avatar user={info?.application.bot ?? null} size={56} />
        </div>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        {info && !done && (
          <>
            <h1>{info.application.name}</h1>
            <p className="muted">
              {info.needs_server ? t("developers.authorize_wants") : info.integration_type === 1 ? t("developers.authorize_wants_account") : t("developers.authorize_wants_signin")}
            </p>
            {info.application.description && <p className="small">{info.application.description}</p>}
            {info.integration_type === 1 && info.installed_for_me && <p className="small muted">{t("developers.already_in_account")}</p>}
            {info.needs_server && (
            <label className="field">
              <span>{t("developers.add_to_server")}</span>
              <select value={server} onChange={(e) => setServer(e.target.value)}>
                <option value="">{t("developers.pick_server")}</option>
                {info.servers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                    {s.installed ? ` (${t("developers.already_added")})` : ""}
                  </option>
                ))}
              </select>
              {info.servers.length === 0 && <small className="muted">{t("developers.no_servers")}</small>}
            </label>
            )}
            <ul className="authorize-scopes">
              {info.scopes.includes("bot") && (
                <li>
                  <Check /> {t("developers.scope_bot")}
                </li>
              )}
              {info.scopes.includes("applications.commands") && (
                <li>
                  <Check /> {info.integration_type === 1 ? t("developers.scope_commands_account") : t("developers.scope_commands")}
                </li>
              )}
              {info.scopes.filter((s) => SCOPE_KEYS[s]).map((s) => (
                <li key={s}>
                  <Check /> {t(`developers.${SCOPE_KEYS[s]}`)}
                </li>
              ))}
            </ul>
            {info.scopes.includes("bot") && perms.length > 0 && (
              <>
                <h2 className="small">{t("developers.will_get")}</h2>
                <ul className="authorize-perms">
                  {perms.map(([k]) => (
                    <li key={k}>
                      <Check /> {t(`common.perms.${k}`)}
                    </li>
                  ))}
                </ul>
              </>
            )}
            {info.sign_in && info.redirect_uri && (
              <p className="muted small">{t("developers.redirect_note", { host: new URL(info.redirect_uri).host })}</p>
            )}
            <p className="muted small">{info.needs_server ? t("developers.authorize_note") : t("developers.authorize_note_account")}</p>
            <div className="row">
              <a className="button" href="/app">
                {t("common.chat.cancel")}
              </a>
              <button className="primary" disabled={(info.needs_server && !server) || busy} onClick={authorize}>
                {t("developers.authorize")}
              </button>
            </div>
          </>
        )}
        {done && info && (
          <div className="stack authorize-done">
            <CircleCheck />
            <h1>{t("developers.authorized", { name: info.application.name })}</h1>
            <a className="button primary" href="/app">
              {t("developers.go_to_app")}
            </a>
          </div>
        )}
      </div>
    </main>
  );
}
