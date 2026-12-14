"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { isUnread, mentionCount } from "@/lib/store";
import { ChannelType, displayName, type Channel, type User } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar, ServerIcon } from "./Avatar";
import { dmName } from "./Sidebar";
import { Hash, MessagesSquare, Volume2 } from "lucide-react";

interface Item {
  key: string;
  kind: "channel" | "dm" | "user" | "server";
  label: string;
  sub?: string;
  icon?: React.ReactNode;
  unread?: boolean;
  mentions?: number;
  go: () => void | Promise<void>;
}

function score(label: string, q: string): number {
  const l = label.toLowerCase();
  if (!q) return 1;
  if (l === q) return 100;
  if (l.startsWith(q)) return 50 - l.length / 100;
  const i = l.indexOf(q);
  if (i >= 0) return 20 - i / 10;
  // Letters in order, like "gnl" for "general".
  let j = 0;
  for (const ch of l) if (ch === q[j]) j++;
  return j === q.length ? 5 : 0;
}

/** Ctrl+K: jump to any channel, DM, friend, or server by typing part of its name. */
export function QuickSwitcher({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const { state, setView, dispatch } = useApp();
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const listRef = useRef<HTMLUListElement>(null);

  const items = useMemo((): Item[] => {
    const out: Item[] = [];
    const meId = state.me?.id;
    for (const c of Object.values(state.dms)) {
      const other = c.recipients?.find((u) => u.id !== meId);
      out.push({
        key: `dm-${c.id}`,
        kind: "dm",
        label: dmName(c, meId),
        icon: <Avatar user={other} size={24} />,
        unread: isUnread(state, c),
        mentions: mentionCount(state, c.id),
        go: () => setView({ kind: "home", dmId: c.id }),
      });
    }
    for (const r of Object.values(state.relationships)) {
      if (r.type !== 1) continue;
      if (Object.values(state.dms).some((c) => c.type === ChannelType.DM && c.recipients?.some((u) => u.id === r.user.id))) continue;
      out.push({
        key: `user-${r.user.id}`,
        kind: "user",
        label: displayName(r.user),
        sub: r.user.username,
        icon: <Avatar user={r.user as User} size={24} />,
        go: async () => {
          const c = await api<Channel>("POST", "/users/@me/channels", { recipient_ids: [r.user.id] });
          dispatch({ type: "dispatch", t: "CHANNEL_CREATE", d: c });
          setView({ kind: "home", dmId: c.id });
        },
      });
    }
    for (const id of state.serverOrder) {
      const s = state.servers[id];
      if (!s) continue;
      out.push({ key: `server-${s.id}`, kind: "server", label: s.name, icon: <span className="qs-server"><ServerIcon name={s.name} icon={s.icon_url} size={24} /></span>, go: () => setView({ kind: "server", serverId: s.id }) });
      for (const c of s.channels) {
        if (c.type === ChannelType.CATEGORY) continue;
        const voice = c.type === ChannelType.VOICE || c.type === ChannelType.STAGE;
        out.push({
          key: `ch-${c.id}`,
          kind: "channel",
          label: c.name ?? "",
          sub: s.name,
          icon: <span className="qs-hash">{voice ? <Volume2 /> : c.type === ChannelType.FORUM ? <MessagesSquare /> : <Hash />}</span>,
          unread: !voice && isUnread(state, c),
          mentions: mentionCount(state, c.id),
          go: () => setView({ kind: "server", serverId: s.id, channelId: c.id }),
        });
      }
    }
    return out;
  }, [state, setView, dispatch]);

  const shown = useMemo(() => {
    let query = q.trim().toLowerCase();
    let only: Item["kind"][] | null = null;
    if (query.startsWith("#")) {
      only = ["channel"];
      query = query.slice(1);
    } else if (query.startsWith("@")) {
      only = ["dm", "user"];
      query = query.slice(1);
    } else if (query.startsWith("*")) {
      only = ["server"];
      query = query.slice(1);
    }
    const list = items
      .filter((i) => !only || only.includes(i.kind))
      .map((i) => ({ i, s: score(i.label, query) + (i.mentions ? 3 : 0) + (i.unread ? 1 : 0) }))
      .filter((x) => x.s > 0);
    if (!query) {
      // With nothing typed, show what needs attention first.
      list.sort((a, b) => (b.i.mentions ?? 0) - (a.i.mentions ?? 0) || Number(!!b.i.unread) - Number(!!a.i.unread));
    } else list.sort((a, b) => b.s - a.s);
    return list.slice(0, 12).map((x) => x.i);
  }, [items, q]);

  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    listRef.current?.querySelector(`[data-i="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const choose = async (it: Item | undefined) => {
    if (!it) return;
    onClose();
    await it.go();
  };

  return (
    <div className="qs-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="qs" role="dialog" aria-modal="true" aria-label={t("common.switcher.title")}>
        <input
          autoFocus
          className="qs-input"
          placeholder={t("common.switcher.placeholder")}
          aria-label={t("common.switcher.placeholder")}
          role="combobox"
          aria-expanded="true"
          aria-controls="qs-list"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setSel((s) => Math.min(s + 1, shown.length - 1));
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setSel((s) => Math.max(s - 1, 0));
            } else if (e.key === "Enter") {
              e.preventDefault();
              choose(shown[sel]);
            } else if (e.key === "Escape") {
              e.preventDefault();
              onClose();
            }
          }}
        />
        <ul className="qs-list" id="qs-list" role="listbox" ref={listRef}>
          {shown.length === 0 && <li className="muted qs-empty">{t("common.switcher.none")}</li>}
          {shown.map((it, i) => (
            <li key={it.key} role="none" data-i={i}>
              <button role="option" aria-selected={i === sel} tabIndex={-1} className={i === sel ? "active" : ""} onMouseEnter={() => setSel(i)} onClick={() => choose(it)}>
                {it.icon}
                <span className={`truncate ${it.unread ? "qs-unread" : ""}`}>{it.label}</span>
                {it.sub && <span className="muted small truncate">{it.sub}</span>}
                {!!it.mentions && <span className="mention-badge">{it.mentions}</span>}
              </button>
            </li>
          ))}
        </ul>
        <p className="qs-tip muted small">{t("common.switcher.tip")}</p>
      </div>
    </div>
  );
}
