"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { Search, X } from "lucide-react";

export interface Gif {
  id: string;
  title: string;
  /** Sent in the message: a direct link to the GIF. */
  url: string;
  /** Small version for the grid (already through the server's image proxy). */
  preview: string;
  width: number;
  height: number;
}

interface GifPage {
  provider: string;
  results: Gif[];
  next_page: number | null;
}

type GifInfo = { enabled: boolean; provider: string };
let info: Promise<GifInfo> | null = null;
/** Whether this server has the GIF picker set up (it needs a free API key in the config). */
export function gifInfo(): Promise<GifInfo> {
  info ??= api<{ gifs?: GifInfo }>("GET", "/instance")
    .then((i) => i.gifs ?? { enabled: false, provider: "" })
    .catch(() => ({ enabled: false, provider: "" }));
  return info;
}

const PROVIDER_NAMES: Record<string, string> = { klipy: "KLIPY", giphy: "GIPHY" };

/** Search and pick a GIF. Trending GIFs show until you type. */
export function GifPicker({ provider, onPick, onClose, className = "" }: { provider: string; onPick: (gif: Gif) => void; onClose: () => void; className?: string }) {
  const { t, locale } = useT();
  const [query, setQuery] = useState("");
  const [gifs, setGifs] = useState<Gif[]>([]);
  const [next, setNext] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const request = useRef(0);
  const name = PROVIDER_NAMES[provider] ?? provider.toUpperCase();

  const load = useCallback(
    async (q: string, page: number) => {
      const id = ++request.current;
      setLoading(true);
      setError("");
      const params = new URLSearchParams({ page: String(page), locale });
      if (q) params.set("q", q);
      try {
        const res = await api<GifPage>("GET", `/gifs/${q ? "search" : "trending"}?${params}`);
        if (id !== request.current) return;
        setGifs((cur) => (page === 1 ? res.results : [...cur, ...res.results.filter((g) => !cur.some((c) => c.id === g.id))]));
        setNext(res.next_page);
      } catch (e) {
        if (id !== request.current) return;
        setError(e instanceof ApiError ? e.message : String(e));
      } finally {
        if (id === request.current) setLoading(false);
      }
    },
    [locale],
  );

  // Search as you type, after a short pause.
  useEffect(() => {
    const q = query.trim();
    const timer = setTimeout(() => {
      scroller.current?.scrollTo({ top: 0 });
      load(q, 1);
    }, q ? 350 : 0);
    return () => clearTimeout(timer);
  }, [query, load]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && onClose();
    window.addEventListener("keydown", key, true);
    // Wait a tick so the click that opened the picker doesn't close it.
    const timer = setTimeout(() => window.addEventListener("mousedown", click), 0);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("mousedown", click);
    };
  }, [onClose]);

  const onScroll = () => {
    const el = scroller.current;
    if (!el || loading || !next) return;
    if (el.scrollTop + el.clientHeight > el.scrollHeight - 300) load(query.trim(), next);
  };

  // Two columns, each GIF placed in the shorter one, so the grid packs like a wall of tiles.
  const columns: Gif[][] = [[], []];
  const heights = [0, 0];
  for (const g of gifs) {
    const col = heights[0] <= heights[1] ? 0 : 1;
    columns[col].push(g);
    heights[col] += g.width && g.height ? g.height / g.width : 1;
  }

  return (
    <div className={`gif-panel ${className}`} ref={ref} role="dialog" aria-label={t("common.gifs.title")}>
      <div className="gif-top">
        <div className="gif-search">
          <Search aria-hidden="true" />
          {/* KLIPY asks apps to use "Search KLIPY" as the placeholder. */}
          <input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("common.gifs.search", { provider: name })}
            aria-label={t("common.gifs.search", { provider: name })}
          />
          {query && (
            <button className="icon-button" onClick={() => setQuery("")} aria-label={t("common.gifs.clear")}>
              <X />
            </button>
          )}
        </div>
      </div>
      <div className="gif-scroll" ref={scroller} onScroll={onScroll}>
        {!query.trim() && gifs.length > 0 && <h4>{t("common.gifs.trending")}</h4>}
        {error ? (
          <p className="gif-empty error" role="alert">{error}</p>
        ) : !loading && gifs.length === 0 ? (
          <p className="gif-empty muted">{t("common.gifs.none")}</p>
        ) : (
          <div className="gif-grid">
            {columns.map((col, i) => (
              <div key={i} className="gif-column">
                {col.map((g) => (
                  <button key={g.id} className="gif-cell" onClick={() => onPick(g)} title={g.title || undefined} aria-label={g.title || t("common.gifs.gif")}>
                    {/* eslint-disable-next-line @next/next/no-img-element */}
                    <img src={g.preview} alt="" loading="lazy" style={g.width && g.height ? { aspectRatio: `${g.width} / ${g.height}` } : undefined} />
                  </button>
                ))}
              </div>
            ))}
          </div>
        )}
        {loading && <p className="gif-empty muted">{t("common.gifs.loading")}</p>}
      </div>
      <div className="gif-footer muted">{t("common.gifs.powered_by", { provider: name })}</div>
    </div>
  );
}
