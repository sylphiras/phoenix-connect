"use client";

import { useEffect, useState } from "react";
import { useParams, useRouter, useSearchParams } from "next/navigation";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { DirectoryApp } from "@/lib/types";
import { Avatar } from "./Avatar";
import { Logo } from "./Logo";
import { ArrowLeft, ExternalLink, Search, Server, SquareSlash, UserPlus } from "lucide-react";

type ListReply = { apps: DirectoryApp[]; more: boolean; categories: string[] };

function Header() {
  const { t } = useT();
  return (
    <header className="apps-header">
      <a className="dev-brand" href="/apps">
        <Logo size={28} /> {t("apps.title")}
      </a>
      <span className="grow" />
      <a href="/app">{t("apps.open_phoenix")}</a>
      <a href="/developers">{t("apps.for_developers")}</a>
    </header>
  );
}

const addToServer = (a: DirectoryApp) => `/oauth2/authorize?client_id=${a.id}&scope=bot+applications.commands&permissions=${a.permissions}`;
const addToAccount = (a: DirectoryApp) => `/oauth2/authorize?client_id=${a.id}&scope=applications.commands&integration_type=1`;

function AddButtons({ app }: { app: DirectoryApp }) {
  const { t } = useT();
  return (
    <div className="row wrap">
      {app.can_add_to_server && (
        <a className="button primary" href={addToServer(app)}>
          <Server aria-hidden="true" /> {t("apps.add_server")}
        </a>
      )}
      {app.can_add_to_account && (
        <a className={`button ${app.can_add_to_server ? "" : "primary"}`} href={addToAccount(app)}>
          <UserPlus aria-hidden="true" /> {t("apps.add_account")}
        </a>
      )}
    </div>
  );
}

/** The App Directory: browse and search listed apps. Works without signing in. */
export function AppDirectory() {
  const { t } = useT();
  const params = useSearchParams();
  const router = useRouter();
  const [q, setQ] = useState(params.get("q") ?? "");
  const category = params.get("category") ?? "";
  const sort = params.get("sort") ?? "popular";
  const [page, setPage] = useState(0);
  const [data, setData] = useState<ListReply | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    const qs = new URLSearchParams({ sort, page: String(page) });
    const term = params.get("q");
    if (term) qs.set("q", term);
    if (category) qs.set("category", category);
    api<ListReply>("GET", `/directory/apps?${qs}`)
      .then((r) => setData((cur) => (page > 0 && cur ? { ...r, apps: [...cur.apps, ...r.apps] } : r)))
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  }, [params, category, sort, page]);

  const go = (patch: Record<string, string>) => {
    const next = new URLSearchParams(params.toString());
    for (const [k, v] of Object.entries(patch)) {
      if (v) next.set(k, v);
      else next.delete(k);
    }
    setPage(0);
    router.push(`/apps?${next}`);
  };

  return (
    <div className="apps-page">
      <Header />
      <section className="apps-hero">
        <h1>{t("apps.hero")}</h1>
        <p className="muted">{t("apps.hero_hint")}</p>
        <form className="apps-search" onSubmit={(e) => { e.preventDefault(); go({ q: q.trim() }); }}>
          <Search aria-hidden="true" />
          <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("apps.search")} aria-label={t("apps.search")} />
        </form>
      </section>
      <div className="apps-body">
        <nav className="apps-cats" aria-label={t("apps.categories")}>
          <button className={!category ? "active" : ""} onClick={() => go({ category: "" })}>{t("apps.all")}</button>
          {(data?.categories ?? []).map((c) => (
            <button key={c} className={category === c ? "active" : ""} onClick={() => go({ category: c })}>{t(`apps.cat_${c}`)}</button>
          ))}
        </nav>
        <main className="stack">
          <div className="row">
            <h2>{category ? t(`apps.cat_${category}`) : params.get("q") ? t("apps.results", { q: params.get("q") ?? "" }) : t("apps.all")}</h2>
            <span className="grow" />
            <select value={sort} onChange={(e) => go({ sort: e.target.value === "popular" ? "" : e.target.value })} aria-label={t("apps.sort")}>
              <option value="popular">{t("apps.sort_popular")}</option>
              <option value="new">{t("apps.sort_new")}</option>
            </select>
          </div>
          {error && <p className="error">{error}</p>}
          {data && data.apps.length === 0 && <p className="muted apps-empty">{t("apps.none")}</p>}
          <ul className="apps-grid">
            {data?.apps.map((a) => (
              <li key={a.id}>
                <a className="apps-card" href={`/apps/${a.id}`}>
                  <Avatar user={a.bot ?? null} size={48} />
                  <div>
                    <strong>{a.name}</strong>
                    <p className="muted small">{a.summary}</p>
                    <p className="apps-meta small">
                      {a.category && <span>{t(`apps.cat_${a.category}`)}</span>}
                      {a.server_count > 0 && <span>{t("apps.servers", { count: a.server_count })}</span>}
                      {a.user_count > 0 && <span>{t("apps.people", { count: a.user_count })}</span>}
                    </p>
                  </div>
                </a>
              </li>
            ))}
          </ul>
          {data?.more && <button onClick={() => setPage((p) => p + 1)}>{t("apps.more")}</button>}
        </main>
      </div>
    </div>
  );
}

/** One app's page in the directory. */
export function DirectoryAppPage() {
  const { t } = useT();
  const { id } = useParams<{ id: string }>();
  const [app, setApp] = useState<DirectoryApp | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    api<DirectoryApp>("GET", `/directory/apps/${id}`)
      .then(setApp)
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  }, [id]);
  const links = app
    ? ([
        ["website_url", app.website_url],
        ["support_url", app.support_url],
        ["privacy_url", app.privacy_url],
        ["terms_url", app.terms_url],
      ] as const).filter(([, v]) => v)
    : [];
  return (
    <div className="apps-page">
      <Header />
      <main className="apps-detail stack">
        <a href="/apps" className="dev-back"><ArrowLeft aria-hidden="true" /> {t("apps.back")}</a>
        {error && <p className="error">{error}</p>}
        {app && (
          <>
            <header className="apps-detail-head">
              <Avatar user={app.bot ?? null} size={80} />
              <div className="stack tight">
                <h1>{app.name}</h1>
                <p className="muted">{app.summary}</p>
                <p className="apps-meta small">
                  {app.category && <a href={`/apps?category=${app.category}`}>{t(`apps.cat_${app.category}`)}</a>}
                  <span>{t("apps.servers", { count: app.server_count })}</span>
                  <span>{t("apps.people", { count: app.user_count })}</span>
                </p>
              </div>
            </header>
            <AddButtons app={app} />
            {app.tags.length > 0 && (
              <ul className="apps-tags">
                {app.tags.map((tag) => (
                  <li key={tag}><a href={`/apps?q=${encodeURIComponent(tag)}`}>{tag}</a></li>
                ))}
              </ul>
            )}
            <section className="dev-card stack">
              <h3>{t("apps.about")}</h3>
              <p className="apps-details">{app.details || app.description || app.summary}</p>
            </section>
            {app.commands && app.commands.length > 0 && (
              <section className="dev-card stack">
                <h3><SquareSlash aria-hidden="true" /> {t("apps.commands")}</h3>
                <ul className="dev-commands">
                  {app.commands.map((c) => (
                    <li key={`${c.type}-${c.name}`}>
                      <div>
                        <strong>{c.type === 1 ? `/${c.name}` : c.name}</strong>
                        {c.description && <p className="muted small">{c.description}</p>}
                      </div>
                      {c.integration_types.includes(1) && <span className="tag">{t("apps.works_everywhere")}</span>}
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {links.length > 0 && (
              <section className="dev-card row wrap">
                {links.map(([k, v]) => (
                  <a key={k} href={v!} target="_blank" rel="noreferrer noopener" className="apps-link">
                    <ExternalLink aria-hidden="true" /> {t(`apps.${k}`)}
                  </a>
                ))}
              </section>
            )}
            <p className="muted small">{t("apps.disclaimer")}</p>
          </>
        )}
      </main>
    </div>
  );
}
