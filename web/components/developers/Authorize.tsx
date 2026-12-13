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
}

/** The "Add app to a server" page that bot invite links open. */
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
    if (!info || !server) return;
    setBusy(true);
    setError("");
    try {
      await api("POST", "/oauth2/authorize", { client_id: info.application.id, scope: info.scopes.join(" "), permissions: info.permissions, server_id: server });
      setDone(server);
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
            <p className="muted">{t("developers.authorize_wants")}</p>
            {info.application.description && <p className="small">{info.application.description}</p>}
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
            <ul className="authorize-scopes">
              {info.scopes.includes("bot") && (
                <li>
                  <Check /> {t("developers.scope_bot")}
                </li>
              )}
              {info.scopes.includes("applications.commands") && (
                <li>
                  <Check /> {t("developers.scope_commands")}
                </li>
              )}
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
            <p className="muted small">{t("developers.authorize_note")}</p>
            <div className="row">
              <a className="button" href="/app">
                {t("common.chat.cancel")}
              </a>
              <button className="primary" disabled={!server || busy} onClick={authorize}>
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
