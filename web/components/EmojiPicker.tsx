"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { useT } from "@/lib/i18n";
import { useApp } from "./AppContext";
import { ServerIcon } from "./Avatar";
import { allCustomEmoji, emojiToken, emojiUrl } from "@/lib/customEmoji";
import type { CustomEmoji } from "@/lib/types";
import { getTone, loadEmoji, recentEmoji, setTone, TONES, rememberEmoji as remember, withTone, type EmojiGroup, type EmojiItem } from "@/lib/emoji";
import { Clock, Flag, Hand, Heart, Lightbulb, PawPrint, Plane, Smile, Utensils, Volleyball } from "lucide-react";
import type { LucideIcon } from "lucide-react";

const GROUP_ICONS: Record<string, LucideIcon> = {
  smileys_emotion: Smile,
  people_body: Hand,
  animals_nature: PawPrint,
  food_drink: Utensils,
  travel_places: Plane,
  activities: Volleyball,
  objects: Lightbulb,
  symbols: Heart,
  flags: Flag,
};
/** Skin tone swatches, light to dark; the first is the default yellow. */
const TONE_COLORS = ["#fbcb3d", "#f6dcc2", "#e0bb95", "#bf8f68", "#9b643d", "#594539"];

/** A full emoji picker with search, categories, recents, and skin tones. */
export function EmojiPicker({ onPick, onClose, className = "" }: { onPick: (emoji: string) => void; onClose: () => void; className?: string }) {
  const { t } = useT();
  const [groups, setGroups] = useState<EmojiGroup[] | null>(null);
  const [query, setQuery] = useState("");
  const [tone, setToneState] = useState(0);
  const [hover, setHover] = useState<EmojiItem | null>(null);
  const [hoverCustom, setHoverCustom] = useState<CustomEmoji | null>(null);
  const { state, view } = useApp();
  const custom = useMemo(() => allCustomEmoji(state, view.kind === "server" ? state.servers[view.serverId] : null), [state, view]);
  const customResults = useMemo(() => {
    const q = query.trim().toLowerCase().replace(/^:|:$/g, "");
    if (!q) return [];
    return custom.flatMap((c) => c.emojis.filter((e) => e.name.toLowerCase().includes(q))).slice(0, 50);
  }, [custom, query]);
  const [recent, setRecent] = useState<string[]>([]);
  const ref = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);

  useEffect(() => {
    loadEmoji().then(setGroups);
    setToneState(getTone());
    setRecent(recentEmoji());
  }, []);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && onClose();
    window.addEventListener("keydown", key, true);
    const id = setTimeout(() => window.addEventListener("mousedown", click), 0);
    return () => {
      clearTimeout(id);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("mousedown", click);
    };
  }, [onClose]);

  const results = useMemo(() => {
    if (!groups || !query.trim()) return null;
    const q = query.trim().toLowerCase().replace(/^:/, "");
    const out: EmojiItem[] = [];
    for (const g of groups) for (const e of g.emojis) if (e.name.includes(q) || e.slug.includes(q.replace(/\s+/g, "_"))) out.push(e);
    return out.slice(0, 200);
  }, [groups, query]);

  const pick = (e: EmojiItem) => {
    const char = withTone(e, tone);
    remember(char);
    onPick(char);
  };

  const cell = (e: EmojiItem) => (
    <button key={e.slug} className="emoji-cell" onClick={() => pick(e)} onMouseEnter={() => { setHover(e); setHoverCustom(null); }} onFocus={() => setHover(e)} aria-label={e.name} title={`:${e.slug}:`}>
      {withTone(e, tone)}
    </button>
  );

  const customCell = (e: CustomEmoji) => (
    <button key={e.id} className="emoji-cell" onClick={() => onPick(emojiToken(e))} onMouseEnter={() => { setHoverCustom(e); setHover(null); }} onFocus={() => { setHoverCustom(e); setHover(null); }} aria-label={`:${e.name}:`} title={`:${e.name}:`}>
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img src={emojiUrl(e.id)} alt="" className="custom-emoji" loading="lazy" />
    </button>
  );

  return (
    <div className={`emoji-panel ${className}`} ref={ref} role="dialog" aria-label={t("common.emoji.title")}>
      <div className="emoji-top">
        <input type="search" autoFocus placeholder={t("common.emoji.search")} aria-label={t("common.emoji.search")} value={query} onChange={(e) => setQuery(e.target.value)} />
        <button
          className="tone-button"
          onClick={() => {
            const n = (tone + 1) % TONES.length;
            setToneState(n);
            setTone(n);
          }}
          aria-label={t("common.emoji.skin_tone")}
          title={t("common.emoji.skin_tone")}
        >
          <span className="tone-swatch" style={{ background: TONE_COLORS[tone] }} />
        </button>
      </div>
      {!query && groups && (
        <nav className="emoji-tabs" aria-label={t("common.emoji.categories")}>
          {recent.length > 0 && (
            <button onClick={() => scroller.current?.querySelector("#emoji-recent")?.scrollIntoView()} title={t("common.emoji.recent")} aria-label={t("common.emoji.recent")}>
              <Clock />
            </button>
          )}
          {custom.map(({ server }) => (
            <button key={server.id} className="emoji-tab-server" onClick={() => scroller.current?.querySelector(`#emoji-server-${server.id}`)?.scrollIntoView()} title={server.name} aria-label={server.name}>
              <ServerIcon name={server.name} icon={server.icon_url} size={20} />
            </button>
          ))}
          {groups.map((g) => (
            <button key={g.slug} onClick={() => scroller.current?.querySelector(`#emoji-${g.slug}`)?.scrollIntoView()} title={g.name} aria-label={g.name}>
              {(() => { const I = GROUP_ICONS[g.slug] ?? Smile; return <I />; })()}
            </button>
          ))}
        </nav>
      )}
      <div className="emoji-scroll" ref={scroller}>
        {!groups && <p className="muted center">{t("common.emoji.loading")}</p>}
        {results &&
          (results.length || customResults.length ? (
            <div className="emoji-grid">
              {customResults.map(customCell)}
              {results.map(cell)}
            </div>
          ) : (
            <p className="muted center">{t("common.emoji.none")}</p>
          ))}
        {!results && groups && (
          <>
            {recent.length > 0 && (
              <section id="emoji-recent">
                <h4>{t("common.emoji.recent")}</h4>
                <div className="emoji-grid">
                  {recent.map((r) => (
                    <button
                      key={r}
                      className="emoji-cell"
                      onClick={() => {
                        remember(r);
                        onPick(r);
                      }}
                    >
                      {r}
                    </button>
                  ))}
                </div>
              </section>
            )}
            {custom.map(({ server, emojis }) => (
              <section key={server.id} id={`emoji-server-${server.id}`}>
                <h4>{server.name}</h4>
                <div className="emoji-grid">{emojis.map(customCell)}</div>
              </section>
            ))}
            {groups.map((g) => (
              <section key={g.slug} id={`emoji-${g.slug}`}>
                <h4>{g.name}</h4>
                <div className="emoji-grid">{g.emojis.map(cell)}</div>
              </section>
            ))}
          </>
        )}
      </div>
      <footer className="emoji-preview" aria-live="polite">
        {hoverCustom && !hover ? (
          <>
            {/* eslint-disable-next-line @next/next/no-img-element */}
            <img src={emojiUrl(hoverCustom.id)} alt="" className="custom-emoji emoji-big" />
            <span className="truncate">
              <strong>:{hoverCustom.name}:</strong>
            </span>
          </>
        ) : hover ? (
          <>
            <span className="emoji-big">{withTone(hover, tone)}</span>
            <span className="truncate">
              <strong>:{hover.slug}:</strong>
            </span>
          </>
        ) : (
          <span className="muted small">{t("common.emoji.hint")}</span>
        )}
      </footer>
    </div>
  );
}
