"use client";

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { findChannel } from "@/lib/mentions";
import { useUi, type SearchState } from "@/lib/ui";
import type { Channel, Message, Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { ResultMessage } from "./Pins";
import { ArrowLeft, ArrowRight, X } from "lucide-react";
import { Search as SearchIcon } from "lucide-react";

const HAS = ["link", "file", "image", "video", "embed"];

/** Search box for the chat header. Searches the whole server, or the DM you're in. */
export function SearchBox({ channel }: { channel: Channel }) {
  const { t } = useT();
  const ui = useUi();
  const [text, setText] = useState("");
  const scope = channel.server_id ? { serverId: channel.server_id } : { channelId: channel.id };
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (text.trim()) ui.setSearch({ query: text.trim(), ...scope });
  };
  return (
    <form className="search-box" role="search" onSubmit={submit}>
      <input
        type="search"
        value={text}
        onChange={(e) => setText(e.target.value)}
        placeholder={t("common.search.placeholder")}
        aria-label={t("common.search.placeholder")}
        title={t("common.search.hint")}
      />
      <span className="search-icon" aria-hidden="true">
        <SearchIcon />
      </span>
    </form>
  );
}

/** Turn "from:alex has:link pinned:true hello" into API parameters. */
function toParams(q: string, server: Server | undefined, people: { id: string; username: string }[]): { params: URLSearchParams; problem?: string } {
  const params = new URLSearchParams();
  const words: string[] = [];
  for (const part of q.split(/\s+/)) {
    const m = /^(from|mentions|has|in|pinned|before|after):(.+)$/i.exec(part);
    if (!m) {
      words.push(part);
      continue;
    }
    const [, key, raw] = m;
    const value = raw.replace(/^[@#]/, "");
    switch (key.toLowerCase()) {
      case "from":
      case "mentions": {
        const u = people.find((p) => p.username.toLowerCase() === value.toLowerCase());
        if (!u) return { params, problem: value };
        params.set(key.toLowerCase() === "from" ? "author_id" : "mentions", u.id);
        break;
      }
      case "has":
        if (!HAS.includes(value.toLowerCase())) return { params, problem: value };
        params.set("has", value.toLowerCase());
        break;
      case "in": {
        const c = server?.channels.find((x) => x.name?.toLowerCase() === value.toLowerCase());
        if (!c) return { params, problem: value };
        params.set("channel_id", c.id);
        break;
      }
      case "pinned":
        params.set("pinned", value === "true" || value === "yes" ? "true" : "false");
        break;
      case "before":
      case "after": {
        const d = new Date(value);
        if (Number.isNaN(d.getTime())) return { params, problem: value };
        // Snowflakes start with milliseconds since the Phoenix epoch (2026-01-01).
        const snow = (BigInt(Math.max(0, d.getTime() - 1767225600000)) << 22n).toString();
        params.set(key.toLowerCase(), snow);
        break;
      }
    }
  }
  if (words.length) params.set("q", words.join(" "));
  return { params };
}

/** Search results in the side panel. */
export function SearchPanel({ search }: { search: SearchState }) {
  const { t } = useT();
  const { state, setView, view } = useApp();
  const ui = useUi();
  const [page, setPage] = useState(0);
  const [result, setResult] = useState<{ total: number; messages: Message[] } | null>(null);
  const [error, setError] = useState("");
  const server = search.serverId ? state.servers[search.serverId] : undefined;

  useEffect(() => setPage(0), [search]);
  useEffect(() => {
    const people = [
      ...(server ? (state.members[server.id] ?? []).map((m) => m.user) : []),
      ...(search.channelId ? state.dms[search.channelId]?.recipients ?? [] : []),
      ...(state.me ? [state.me] : []),
    ];
    const { params, problem } = toParams(search.query, server, people);
    if (problem) {
      setResult({ total: 0, messages: [] });
      setError(t("common.search.unknown_filter", { value: problem }));
      return;
    }
    params.set("offset", String(page * 25));
    setError("");
    setResult(null);
    const path = search.serverId ? `/servers/${search.serverId}/messages/search` : `/channels/${search.channelId}/messages/search`;
    api<{ total: number; messages: Message[] }>("GET", `${path}?${params}`)
      .then(setResult)
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [search, page]);

  const jump = (m: Message) => {
    const found = findChannel(state, m.channel_id);
    if (found?.server) {
      const c = found.channel;
      if (c.type === 11 || c.type === 12) setView({ kind: "server", serverId: found.server.id, channelId: c.parent_id ?? undefined, threadId: c.id, messageId: m.id });
      else setView({ kind: "server", serverId: found.server.id, channelId: c.id, messageId: m.id });
    } else setView({ kind: "home", dmId: m.channel_id, messageId: m.id });
    ui.setSideOpen(false);
  };
  void view;

  const pages = result ? Math.ceil(result.total / 25) : 0;
  return (
    <aside className="search-panel" aria-label={t("common.search.results")}>
      <header className="search-panel-header">
        <strong>{result ? t("common.search.count", { count: result.total }) : t("common.search.searching")}</strong>
        <button className="icon-button" onClick={() => ui.setSearch(null)} aria-label={t("common.search.close")} title={t("common.search.close")}>
          <X />
        </button>
      </header>
      <p className="muted small search-query">“{search.query}”</p>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      {result?.messages.length === 0 && !error && (
        <div className="empty-state">
          <SearchIcon aria-hidden="true" />
          <p>{t("common.search.none")}</p>
        </div>
      )}
      <ul className="result-list">
        {result?.messages.map((m) => (
          <li key={m.id} className="result">
            <ResultMessage message={m} channelName={findChannel(state, m.channel_id)?.channel.name ?? undefined} />
            <div className="result-actions">
              <button onClick={() => jump(m)}>{t("common.pins.jump")}</button>
            </div>
          </li>
        ))}
      </ul>
      {pages > 1 && (
        <nav className="row pager" aria-label={t("common.search.pages")}>
          <button disabled={page === 0} onClick={() => setPage(page - 1)}>
            <ArrowLeft />
          </button>
          <span className="muted small">
            {page + 1} / {pages}
          </span>
          <button disabled={page + 1 >= pages} onClick={() => setPage(page + 1)}>
            <ArrowRight />
          </button>
        </nav>
      )}
      <details className="search-help">
        <summary>{t("common.search.filters")}</summary>
        <ul className="small muted">
          <li>
            <code>from:username</code> · <code>mentions:username</code>
          </li>
          <li>
            <code>has:link</code> · <code>has:file</code> · <code>has:image</code> · <code>has:video</code>
          </li>
          <li>
            <code>in:channel</code> · <code>pinned:true</code>
          </li>
          <li>
            <code>before:2026-12-01</code> · <code>after:2026-11-01</code>
          </li>
        </ul>
      </details>
    </aside>
  );
}
