"use client";

import { useCallback, useEffect, useMemo, useState } from "react";
import { useRouter } from "next/navigation";
import { api, ApiError, getToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { uploadMedia } from "@/lib/settings";
import type { ApplicationCommand, DirectoryListing, OwnedApp } from "@/lib/types";
import { PERM_GROUPS } from "../ServerAdmin";
import { Avatar } from "../Avatar";
import { Logo } from "../Logo";
import { ArrowLeft, BookOpen, Bot, Check, Copy, KeyRound, LayoutGrid, Link2, LogIn, Plus, PlugZap, Settings2, SquareSlash, Trash2 } from "lucide-react";

type Tab = "general" | "bot" | "install" | "oauth" | "directory" | "commands" | "compat";

const DOCS = "https://github.com/sylphiras/phoenix-connect/blob/main/docs";

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

export function CopyField({ label, value, secret }: { label: string; value: string; secret?: boolean }) {
  const { t } = useT();
  const [copied, setCopied] = useState(false);
  return (
    <label className="field">
      <span>{label}</span>
      <div className="copy-field">
        <input readOnly value={value} type={secret ? "password" : "text"} onFocus={(e) => e.target.select()} />
        <button
          type="button"
          onClick={() => {
            navigator.clipboard?.writeText(value);
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          }}
        >
          {copied ? <Check /> : <Copy />} {copied ? t("developers.copied") : t("developers.copy")}
        </button>
      </div>
    </label>
  );
}

export function DeveloperPortal() {
  const { t } = useT();
  const router = useRouter();
  const [apps, setApps] = useState<OwnedApp[] | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("general");
  const [error, setError] = useState("");
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState("");

  const load = useCallback(() => {
    api<OwnedApp[]>("GET", "/applications")
      .then((list) => {
        setApps(list);
        setSel((s) => s ?? list[0]?.id ?? null);
      })
      .catch((e) => setError(errText(e)));
  }, []);
  useEffect(() => {
    if (!getToken()) {
      router.replace(`/login?next=${encodeURIComponent("/developers")}`);
      return;
    }
    load();
  }, [router, load]);

  const app = apps?.find((a) => a.id === sel) ?? null;
  const replace = (a: OwnedApp) => setApps((cur) => (cur ?? []).map((x) => (x.id === a.id ? a : x)));

  const create = async () => {
    setError("");
    try {
      const a = await api<OwnedApp>("POST", "/applications", { name: newName });
      setApps((cur) => [...(cur ?? []), a]);
      setSel(a.id);
      setTab("bot");
      setCreating(false);
      setNewName("");
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className="dev-portal">
      <aside className="dev-nav">
        <a className="dev-brand" href="/app">
          <Logo size={28} /> <span>{t("developers.title")}</span>
        </a>
        <a className="dev-back muted small" href="/app">
          <ArrowLeft /> {t("developers.back")}
        </a>
        <h2 className="muted small">{t("developers.my_apps")}</h2>
        <ul>
          {apps?.map((a) => (
            <li key={a.id}>
              <button className={a.id === sel ? "active" : ""} onClick={() => setSel(a.id)}>
                <Avatar user={a.bot ?? null} size={24} />
                <span className="truncate">{a.name}</span>
                {a.online && <span className="dot online" title={t("developers.online")} />}
              </button>
            </li>
          ))}
        </ul>
        <button className="primary" onClick={() => setCreating(true)}>
          <Plus /> {t("developers.new_app")}
        </button>
        <nav className="dev-docs">
          <h2 className="muted small">{t("developers.docs")}</h2>
          <a href={`${DOCS}/bots.md`} target="_blank" rel="noopener">
            <BookOpen /> {t("developers.doc_bots")}
          </a>
          <a href={`${DOCS}/api.md`} target="_blank" rel="noopener">
            <BookOpen /> {t("developers.doc_api")}
          </a>
          <a href={`${DOCS}/gateway.md`} target="_blank" rel="noopener">
            <BookOpen /> {t("developers.doc_gateway")}
          </a>
          <a href={`${DOCS}/discord-compat.md`} target="_blank" rel="noopener">
            <BookOpen /> {t("developers.doc_discord")}
          </a>
        </nav>
      </aside>
      <main className="dev-main">
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        {creating && (
          <section className="dev-card">
            <h2>{t("developers.new_app")}</h2>
            <p className="muted">{t("developers.new_app_hint")}</p>
            <label className="field">
              <span>{t("developers.name")}</span>
              <input autoFocus value={newName} maxLength={32} onChange={(e) => setNewName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && create()} />
            </label>
            <div className="row">
              <button onClick={() => setCreating(false)}>{t("common.chat.cancel")}</button>
              <button className="primary" disabled={newName.trim().length < 2} onClick={create}>
                {t("developers.create")}
              </button>
            </div>
          </section>
        )}
        {apps?.length === 0 && !creating && (
          <section className="dev-card dev-empty">
            <Bot />
            <h2>{t("developers.empty_title")}</h2>
            <p className="muted">{t("developers.empty_hint")}</p>
            <button className="primary" onClick={() => setCreating(true)}>
              <Plus /> {t("developers.new_app")}
            </button>
          </section>
        )}
        {app && !creating && (
          <>
            <header className="dev-header">
              <Avatar user={app.bot ?? null} size={48} />
              <div>
                <h1>{app.name}</h1>
                <p className="muted small">
                  {app.online ? t("developers.online") : t("developers.offline")} · {t("developers.server_count", { count: app.approximate_guild_count })}
                </p>
              </div>
            </header>
            <nav className="tabs" role="tablist">
              {(
                [
                  ["general", Settings2],
                  ["bot", Bot],
                  ["install", Link2],
                  ["oauth", LogIn],
                  ["directory", LayoutGrid],
                  ["commands", SquareSlash],
                  ["compat", PlugZap],
                ] as const
              ).map(([k, Icon]) => (
                <button key={k} role="tab" aria-selected={tab === k} className={tab === k ? "active" : ""} onClick={() => setTab(k)}>
                  <Icon /> {t(`developers.tab_${k}`)}
                </button>
              ))}
            </nav>
            {tab === "general" && (
              <GeneralTab
                key={app.id}
                app={app}
                onSaved={replace}
                onDeleted={() => {
                  setApps((cur) => (cur ?? []).filter((x) => x.id !== app.id));
                  setSel(null);
                }}
              />
            )}
            {tab === "bot" && <BotTab key={app.id} app={app} onSaved={replace} />}
            {tab === "install" && <InstallTab key={app.id} app={app} onSaved={replace} />}
            {tab === "oauth" && <OAuthTab key={app.id} app={app} onSaved={replace} />}
            {tab === "directory" && <DirectoryTab key={app.id} app={app} />}
            {tab === "commands" && <CommandsTab key={app.id} app={app} />}
            {tab === "compat" && <CompatTab key={app.id} app={app} />}
          </>
        )}
      </main>
    </div>
  );
}

function GeneralTab({ app, onSaved, onDeleted }: { app: OwnedApp; onSaved: (a: OwnedApp) => void; onDeleted: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(app.name);
  const [description, setDescription] = useState(app.description);
  const [icon, setIcon] = useState(app.icon_url);
  const [endpoint, setEndpoint] = useState(app.interactions_endpoint_url ?? "");
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setError("");
    setBusy(true);
    try {
      onSaved(await api<OwnedApp>("PATCH", `/applications/${app.id}`, { name, description, icon_url: icon, interactions_endpoint_url: endpoint.trim() || null }));
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    if (!confirm(t("developers.delete_confirm", { name: app.name }))) return;
    try {
      await api("DELETE", `/applications/${app.id}`);
      onDeleted();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <section className="dev-card stack">
      <div className="dev-icon-row">
        <Avatar user={app.bot ? { ...app.bot, avatar_url: icon } : null} size={80} />
        <label className="button-like">
          {t("developers.upload_icon")}
          <input
            type="file"
            accept="image/*"
            hidden
            onChange={async (e) => {
              const f = e.target.files?.[0];
              if (!f) return;
              try {
                setIcon(await uploadMedia(f));
              } catch (err) {
                setError(errText(err));
              }
            }}
          />
        </label>
        {icon && <button onClick={() => setIcon(null)}>{t("developers.remove_icon")}</button>}
      </div>
      <label className="field">
        <span>{t("developers.name")}</span>
        <input value={name} maxLength={32} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="field">
        <span>{t("developers.description")}</span>
        <textarea value={description} maxLength={400} onChange={(e) => setDescription(e.target.value)} placeholder={t("developers.description_hint")} />
      </label>
      <CopyField label={t("developers.app_id")} value={app.id} />
      <CopyField label={t("developers.public_key")} value={app.verify_key} />
      <label className="field">
        <span>{t("developers.endpoint")}</span>
        <input value={endpoint} placeholder="https://example.com/interactions" onChange={(e) => setEndpoint(e.target.value)} />
        <small className="muted">{t("developers.endpoint_hint")}</small>
      </label>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      <div className="row dev-actions">
        <button className="danger" onClick={remove}>
          <Trash2 /> {t("developers.delete")}
        </button>
        <button className="primary" onClick={save} disabled={busy}>
          {saved ? t("developers.saved") : t("developers.save")}
        </button>
      </div>
    </section>
  );
}

const INTENTS: [string, number][] = [
  ["presence", 1 << 13],
  ["members", 1 << 15],
  ["message_content", 1 << 19],
];

function BotTab({ app, onSaved }: { app: OwnedApp; onSaved: (a: OwnedApp) => void }) {
  const { t } = useT();
  const [token, setToken] = useState<string | null>(null);
  const [error, setError] = useState("");
  const reset = async () => {
    if (app.has_bot_token && !confirm(t("developers.reset_confirm"))) return;
    try {
      const r = await api<{ token: string }>("POST", `/applications/${app.id}/bot/reset`);
      setToken(r.token);
      onSaved({ ...app, has_bot_token: true });
    } catch (e) {
      setError(errText(e));
    }
  };
  const patch = async (body: Record<string, unknown>) => {
    setError("");
    try {
      onSaved(await api<OwnedApp>("PATCH", `/applications/${app.id}`, body));
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <section className="dev-card stack">
      <div className="dev-row">
        <Avatar user={app.bot ?? null} size={40} />
        <div>
          <strong>{app.bot?.display_name || app.name}</strong>
          <p className="muted small">@{app.bot?.username}</p>
        </div>
      </div>
      <h3>
        <KeyRound /> {t("developers.token")}
      </h3>
      <p className="muted small">{t("developers.token_hint")}</p>
      {token ? (
        <>
          <CopyField label={t("developers.token_once")} value={token} />
          <p className="warning small">{t("developers.token_warning")}</p>
        </>
      ) : null}
      <div className="row">
        <button className="primary" onClick={reset}>
          {app.has_bot_token ? t("developers.reset_token") : t("developers.make_token")}
        </button>
      </div>
      <label className="switch-row">
        <span>
          <span className="switch-label">{t("developers.public_bot")}</span>
          <span className="switch-hint">{t("developers.public_bot_hint")}</span>
        </span>
        <input type="checkbox" className="switch" checked={app.bot_public} onChange={(e) => patch({ bot_public: e.target.checked })} />
      </label>
      <h3>{t("developers.intents")}</h3>
      <p className="muted small">{t("developers.intents_hint")}</p>
      {INTENTS.map(([k, bit]) => (
        <label key={k} className="switch-row">
          <span>
            <span className="switch-label">{t(`developers.intent_${k}`)}</span>
            <span className="switch-hint">{t(`developers.intent_${k}_hint`)}</span>
          </span>
          <input type="checkbox" className="switch" checked={(app.flags & (bit | (bit >> 1))) !== 0} onChange={(e) => patch({ flags: e.target.checked ? app.flags | bit : app.flags & ~bit })} />
        </label>
      ))}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

function InstallTab({ app, onSaved }: { app: OwnedApp; onSaved: (a: OwnedApp) => void }) {
  const { t } = useT();
  const [perms, setPerms] = useState(BigInt(app.install_params.permissions || "0"));
  const [bot, setBot] = useState(true);
  const [commands, setCommands] = useState(true);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  const origin = typeof window === "undefined" ? "" : window.location.origin;
  const scopes = [bot && "bot", commands && "applications.commands"].filter(Boolean).join("+");
  const url = `${origin}/oauth2/authorize?client_id=${app.id}&scope=${scopes}${bot ? `&permissions=${perms}` : ""}`;
  const accountUrl = `${origin}/oauth2/authorize?client_id=${app.id}&scope=applications.commands&integration_type=1`;
  const types = app.integration_types ?? [0];
  const setTypes = async (next: number[]) => {
    setError("");
    try {
      onSaved(await api<OwnedApp>("PATCH", `/applications/${app.id}`, { integration_types: next }));
    } catch (e) {
      setError(errText(e));
    }
  };
  const toggleType = (n: number, on: boolean) => setTypes(on ? [...new Set([...types, n])].sort() : types.filter((x) => x !== n));
  const save = async () => {
    try {
      onSaved(await api<OwnedApp>("PATCH", `/applications/${app.id}`, { default_permissions: perms.toString() }));
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <section className="dev-card stack">
      <h3>{t("developers.install_where")}</h3>
      <label className="check">
        <input type="checkbox" checked={types.includes(0)} onChange={(e) => toggleType(0, e.target.checked)} /> {t("developers.install_servers")}
      </label>
      <label className="check">
        <input type="checkbox" checked={types.includes(1)} onChange={(e) => toggleType(1, e.target.checked)} /> {t("developers.install_accounts")}
      </label>
      <p className="muted small">{t("developers.install_accounts_hint")}</p>
      {types.includes(1) && <CopyField label={t("developers.account_url")} value={accountUrl} />}
      {types.includes(0) && (
      <>
      <h3>{t("developers.invite_link")}</h3>
      <p className="muted small">{t("developers.invite_hint")}</p>
      <div className="row">
        <label className="check">
          <input type="checkbox" checked={bot} onChange={(e) => setBot(e.target.checked)} /> bot
        </label>
        <label className="check">
          <input type="checkbox" checked={commands} onChange={(e) => setCommands(e.target.checked)} /> applications.commands
        </label>
      </div>
      <CopyField label={t("developers.generated_url")} value={url} />
      {bot && (
        <>
          <h3>{t("developers.bot_permissions")}</h3>
          <p className="muted small">{t("developers.permissions_value", { value: perms.toString() })}</p>
          <div className="dev-perms">
            {PERM_GROUPS.map((g) => (
              <fieldset key={g.group}>
                <legend>{t(`common.perms.group_${g.group}`)}</legend>
                {g.perms.map(([k, n]) => {
                  const bit = 1n << BigInt(n);
                  return (
                    <label key={k} className="check">
                      <input type="checkbox" checked={(perms & bit) !== 0n} onChange={(e) => setPerms(e.target.checked ? perms | bit : perms & ~bit)} /> {t(`common.perms.${k}`)}
                    </label>
                  );
                })}
              </fieldset>
            ))}
          </div>
          <div className="row dev-actions">
            <button className="primary" onClick={save}>
              {saved ? t("developers.saved") : t("developers.save_default_perms")}
            </button>
          </div>
        </>
      )}
      </>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

const SIGN_IN_SCOPES = ["identify", "email", "guilds"] as const;

function OAuthTab({ app, onSaved }: { app: OwnedApp; onSaved: (a: OwnedApp) => void }) {
  const { t } = useT();
  const [secret, setSecret] = useState<string | null>(null);
  const [redirects, setRedirects] = useState(app.redirect_uris.join("\n"));
  const [redirect, setRedirect] = useState(app.redirect_uris[0] ?? "");
  const [scopes, setScopes] = useState<string[]>(["identify"]);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  const origin = typeof window === "undefined" ? "" : window.location.origin;
  const resetSecret = async () => {
    if (app.has_client_secret && !confirm(t("developers.secret_reset_confirm"))) return;
    try {
      const r = await api<{ secret: string }>("POST", `/applications/${app.id}/secret/reset`);
      setSecret(r.secret);
      onSaved({ ...app, has_client_secret: true });
    } catch (e) {
      setError(errText(e));
    }
  };
  const saveRedirects = async () => {
    setError("");
    try {
      const list = redirects.split("\n").map((x) => x.trim()).filter(Boolean);
      const a = await api<OwnedApp>("PATCH", `/applications/${app.id}`, { redirect_uris: list });
      onSaved(a);
      if (!a.redirect_uris.includes(redirect)) setRedirect(a.redirect_uris[0] ?? "");
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(errText(e));
    }
  };
  const url = redirect
    ? `${origin}/oauth2/authorize?client_id=${app.id}&response_type=code&redirect_uri=${encodeURIComponent(redirect)}&scope=${scopes.join("+")}`
    : "";
  return (
    <section className="dev-card stack">
      <p className="muted small">{t("developers.oauth_hint")}</p>
      <CopyField label={t("developers.client_id")} value={app.id} />
      <div className="stack tight">
        <span className="label-text">{t("developers.client_secret")}</span>
        {secret ? (
          <>
            <CopyField label="" value={secret} />
            <p className="warning small">{t("developers.secret_once")}</p>
          </>
        ) : (
          <p className="muted small">{app.has_client_secret ? t("developers.secret_hidden") : t("developers.secret_none")}</p>
        )}
        <div className="row">
          <button onClick={resetSecret}>
            <KeyRound /> {app.has_client_secret ? t("developers.secret_reset") : t("developers.secret_make")}
          </button>
        </div>
      </div>
      <label className="field">
        <span>{t("developers.redirects")}</span>
        <textarea rows={3} value={redirects} onChange={(e) => setRedirects(e.target.value)} placeholder="https://example.com/callback" />
        <small className="muted">{t("developers.redirects_hint")}</small>
      </label>
      <div className="row dev-actions">
        <button className="primary" onClick={saveRedirects}>{saved ? t("developers.saved") : t("developers.save")}</button>
      </div>
      <h3>{t("developers.signin_url")}</h3>
      {app.redirect_uris.length === 0 ? (
        <p className="muted small">{t("developers.signin_needs_redirect")}</p>
      ) : (
        <>
          <div className="row wrap">
            {SIGN_IN_SCOPES.map((sc) => (
              <label key={sc} className="check">
                <input type="checkbox" checked={scopes.includes(sc)} onChange={(e) => setScopes(e.target.checked ? [...scopes, sc] : scopes.filter((x) => x !== sc))} /> {sc}
              </label>
            ))}
          </div>
          <label className="field">
            <span>{t("developers.redirect")}</span>
            <select value={redirect} onChange={(e) => setRedirect(e.target.value)}>
              {app.redirect_uris.map((u) => (
                <option key={u} value={u}>{u}</option>
              ))}
            </select>
          </label>
          {url && <CopyField label={t("developers.generated_url")} value={url} />}
          <CopyField label={t("developers.token_url")} value={`${origin}/api/v1/oauth2/token`} />
          <p className="muted small">{t("developers.oauth_endpoints")}</p>
        </>
      )}
      {error && <p className="error" role="alert">{error}</p>}
    </section>
  );
}

function DirectoryTab({ app }: { app: OwnedApp }) {
  const { t } = useT();
  const [l, setL] = useState<DirectoryListing | null>(null);
  const [tags, setTags] = useState("");
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    api<DirectoryListing>("GET", `/applications/${app.id}/directory`)
      .then((x) => {
        setL(x);
        setTags(x.tags.join(", "));
      })
      .catch((e) => setError(errText(e)));
  }, [app.id]);
  if (!l) return error ? <p className="error">{error}</p> : null;
  const set = (patch: Partial<DirectoryListing>) => setL({ ...l, ...patch });
  const save = async (listed = l.listed) => {
    setError("");
    try {
      const x = await api<DirectoryListing>("PATCH", `/applications/${app.id}/directory`, {
        listed,
        summary: l.summary,
        details: l.details ?? "",
        category: l.category ?? "",
        tags: tags.split(",").map((s) => s.trim()).filter(Boolean),
        website_url: l.website_url ?? "",
        support_url: l.support_url ?? "",
        privacy_url: l.privacy_url ?? "",
        terms_url: l.terms_url ?? "",
      });
      setL(x);
      setTags(x.tags.join(", "));
      setSaved(true);
      setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <section className="dev-card stack">
      <p className="muted small">{t("developers.directory_hint")}</p>
      {l.hidden_by_staff && <p className="warning">{t("developers.directory_hidden")}</p>}
      <p>
        <strong>{l.listed ? t("developers.directory_listed") : t("developers.directory_unlisted")}</strong>
        {l.listed && (
          <>
            {" · "}
            <a href={`/apps/${app.id}`} target="_blank" rel="noreferrer">{t("developers.directory_view")}</a>
          </>
        )}
      </p>
      <label className="field">
        <span>{t("developers.directory_summary")}</span>
        <input value={l.summary} maxLength={120} onChange={(e) => set({ summary: e.target.value })} />
      </label>
      <label className="field">
        <span>{t("developers.directory_category")}</span>
        <select value={l.category ?? ""} onChange={(e) => set({ category: e.target.value || null })}>
          <option value="">{t("developers.directory_pick")}</option>
          {l.categories.map((c) => (
            <option key={c} value={c}>{t(`apps.cat_${c}`)}</option>
          ))}
        </select>
      </label>
      <label className="field">
        <span>{t("developers.directory_tags")}</span>
        <input value={tags} onChange={(e) => setTags(e.target.value)} placeholder="moderation, logging" />
      </label>
      <label className="field">
        <span>{t("developers.directory_details")}</span>
        <textarea rows={6} maxLength={4000} value={l.details ?? ""} onChange={(e) => set({ details: e.target.value })} />
      </label>
      {(["website_url", "support_url", "privacy_url", "terms_url"] as const).map((k) => (
        <label key={k} className="field">
          <span>{t(`developers.directory_${k}`)}</span>
          <input type="url" value={l[k] ?? ""} onChange={(e) => set({ [k]: e.target.value } as Partial<DirectoryListing>)} placeholder="https://" />
        </label>
      ))}
      <div className="row dev-actions">
        <button onClick={() => save()}>{saved ? t("developers.saved") : t("developers.save")}</button>
        <span className="grow" />
        {l.listed ? (
          <button className="danger" onClick={() => save(false)}>{t("developers.directory_unlist")}</button>
        ) : (
          <button className="primary" onClick={() => save(true)}>{t("developers.directory_list")}</button>
        )}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </section>
  );
}

const TEMPLATE = `{
  "name": "hello",
  "description": "Say hello",
  "options": [
    { "type": 3, "name": "to", "description": "Who to greet", "required": false }
  ]
}`;

function CommandsTab({ app }: { app: OwnedApp }) {
  const { t } = useT();
  const [cmds, setCmds] = useState<ApplicationCommand[] | null>(null);
  const [editing, setEditing] = useState<ApplicationCommand | "new" | null>(null);
  const [json, setJson] = useState(TEMPLATE);
  const [error, setError] = useState("");
  const load = useCallback(() => {
    api<ApplicationCommand[]>("GET", `/applications/${app.id}/commands`)
      .then(setCmds)
      .catch((e) => setError(errText(e)));
  }, [app.id]);
  useEffect(load, [load]);
  const kinds = useMemo(() => ["", "/", t("developers.user_command"), t("developers.message_command")], [t]);
  const open = (c: ApplicationCommand | "new") => {
    setError("");
    setEditing(c);
    if (c === "new") setJson(TEMPLATE);
    else {
      const { name, description, options, type, default_member_permissions, dm_permission, nsfw } = c;
      setJson(JSON.stringify({ name, type, description, options, default_member_permissions, dm_permission, nsfw }, null, 2));
    }
  };
  const save = async () => {
    setError("");
    let body: unknown;
    try {
      body = JSON.parse(json);
    } catch {
      return setError(t("developers.bad_json"));
    }
    try {
      if (editing === "new") await api("POST", `/applications/${app.id}/commands`, body);
      else if (editing) await api("PATCH", `/applications/${app.id}/commands/${editing.id}`, body);
      setEditing(null);
      load();
    } catch (e) {
      setError(errText(e));
    }
  };
  const remove = async (c: ApplicationCommand) => {
    if (!confirm(t("developers.delete_command", { name: c.name }))) return;
    await api("DELETE", `/applications/${app.id}/commands/${c.id}`).catch((e) => setError(errText(e)));
    load();
  };
  return (
    <section className="dev-card stack">
      <div className="dev-row">
        <div>
          <h3>{t("developers.commands")}</h3>
          <p className="muted small">{t("developers.commands_hint")}</p>
        </div>
        <button className="primary" onClick={() => open("new")}>
          <Plus /> {t("developers.new_command")}
        </button>
      </div>
      {editing && (
        <div className="stack">
          <label className="field">
            <span>{editing === "new" ? t("developers.new_command") : `/${editing.name}`}</span>
            <textarea className="code" rows={14} value={json} onChange={(e) => setJson(e.target.value)} spellCheck={false} />
            <small className="muted">{t("developers.command_json_hint")}</small>
          </label>
          <div className="row dev-actions">
            <button onClick={() => setEditing(null)}>{t("common.chat.cancel")}</button>
            <button className="primary" onClick={save}>
              {t("developers.save")}
            </button>
          </div>
        </div>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {cmds?.length === 0 && !editing && <p className="muted">{t("developers.no_commands")}</p>}
      <ul className="dev-commands">
        {cmds?.map((c) => (
          <li key={c.id}>
            <span className="dev-kind">{kinds[c.type]}</span>
            <div>
              <strong>{c.type === 1 ? `/${c.name}` : c.name}</strong>
              <p className="muted small">{c.description || "—"}</p>
            </div>
            <button onClick={() => open(c)}>{t("developers.edit")}</button>
            <button className="danger" onClick={() => remove(c)} aria-label={t("developers.delete")}>
              <Trash2 />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

type CompatUse = { method: string; route: string; supported: boolean; hits: number; last_used_at: string };
type CompatReport = { used: CompatUse[]; total: number; unsupported: number; score: number | null; supported_routes: string[] };

/** What the bot has used through the Discord-compatible API, and whether Phoenix handled it. */
function CompatTab({ app }: { app: OwnedApp }) {
  const { t } = useT();
  const [report, setReport] = useState<CompatReport | null>(null);
  const [error, setError] = useState("");
  const [showAll, setShowAll] = useState(false);
  const load = useCallback(() => {
    api<CompatReport>("GET", `/applications/${app.id}/compatibility`)
      .then(setReport)
      .catch((e) => setError(errText(e)));
  }, [app.id]);
  useEffect(load, [load]);
  const origin = typeof window === "undefined" ? "" : window.location.origin;
  const reset = async () => {
    if (!confirm(t("developers.compat_reset_confirm"))) return;
    await api("DELETE", `/applications/${app.id}/compatibility`).catch((e) => setError(errText(e)));
    load();
  };
  const missing = report?.used.filter((u) => !u.supported) ?? [];
  const working = report?.used.filter((u) => u.supported) ?? [];
  return (
    <div className="stack">
      <section className="dev-card stack">
        <h3>{t("developers.compat_title")}</h3>
        <p className="muted small">{t("developers.compat_hint")}</p>
        <CopyField label={t("developers.compat_api_base")} value={`${origin}/api/v10`} />
        <CopyField label={t("developers.compat_gateway")} value={`${origin.replace(/^http/, "ws")}/discord-gateway`} />
        <p className="muted small">
          {t("developers.compat_how")}{" "}
          <a href={`${DOCS}/discord-compat.md`} target="_blank" rel="noreferrer">
            {t("developers.compat_guide")}
          </a>
        </p>
      </section>
      <section className="dev-card stack">
        <div className="dev-row">
          <div>
            <h3>{t("developers.compat_report")}</h3>
            <p className="muted small">{t("developers.compat_report_hint")}</p>
          </div>
          <div className="row">
            <button onClick={load}>{t("developers.compat_refresh")}</button>
            {!!report?.total && <button onClick={reset}>{t("developers.compat_reset")}</button>}
          </div>
        </div>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        {report && report.total === 0 && <p className="muted">{t("developers.compat_empty")}</p>}
        {report && report.total > 0 && (
          <>
            <div className={`compat-score ${missing.length ? "warn" : "ok"}`}>
              <strong>{report.score}%</strong>
              <span>
                {missing.length
                  ? t("developers.compat_some_missing", { count: missing.length })
                  : t("developers.compat_all_good", { count: report.total })}
              </span>
            </div>
            {missing.length > 0 && (
              <>
                <h4>{t("developers.compat_missing")}</h4>
                <ul className="compat-list">
                  {missing.map((u) => (
                    <li key={u.method + u.route} className="bad">
                      <code>
                        {u.method} {u.route}
                      </code>
                      <span className="muted small">{t("developers.compat_hits", { count: u.hits })}</span>
                    </li>
                  ))}
                </ul>
              </>
            )}
            <h4>{t("developers.compat_working")}</h4>
            <ul className="compat-list">
              {working.map((u) => (
                <li key={u.method + u.route}>
                  <Check aria-hidden />
                  <code>
                    {u.method} {u.route}
                  </code>
                  <span className="muted small">{t("developers.compat_hits", { count: u.hits })}</span>
                </li>
              ))}
            </ul>
          </>
        )}
      </section>
      <section className="dev-card stack">
        <div className="dev-row">
          <h3>{t("developers.compat_supported")}</h3>
          <button onClick={() => setShowAll((v) => !v)}>{showAll ? t("developers.compat_hide") : t("developers.compat_show")}</button>
        </div>
        {showAll && (
          <ul className="compat-list">
            {report?.supported_routes.map((r) => (
              <li key={r}>
                <code>{r}</code>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
