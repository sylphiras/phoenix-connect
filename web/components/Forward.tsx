"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { findChannel } from "@/lib/mentions";
import { formatDateTime } from "@/lib/settings";
import { ChannelType, displayName, has, Perm, type Channel, type ForwardSnapshot, type Message } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar, ServerIcon } from "./Avatar";
import { Markdown } from "./Markdown";
import { Attachments } from "./MessageExtras";
import { Modal } from "./Modal";
import { dmName } from "./Sidebar";
import { ResultMessage } from "./Pins";
import { ChartBar, Forward, Inbox, MailOpen } from "lucide-react";

/** Go to a message anywhere: a server channel, a thread, or a DM. */
export function useJump() {
  const { state, setView } = useApp();
  return (channelId: string, messageId: string) => {
    const found = findChannel(state, channelId);
    if (found?.server) {
      const c = found.channel;
      if (c.type === ChannelType.THREAD_PUBLIC || c.type === ChannelType.THREAD_PRIVATE)
        setView({ kind: "server", serverId: found.server.id, channelId: c.parent_id ?? undefined, threadId: c.id, messageId });
      else setView({ kind: "server", serverId: found.server.id, channelId: c.id, messageId });
    } else if (state.dms[channelId]) setView({ kind: "home", dmId: channelId, messageId });
  };
}

/** The copy of a forwarded message, shown inside the message that forwarded it. */
export function ForwardedView({ snap }: { snap: ForwardSnapshot }) {
  const { t } = useT();
  const { state } = useApp();
  const jump = useJump();
  const where = findChannel(state, snap.channel_id);
  const canOpen = !!where || !!state.dms[snap.channel_id];
  return (
    <div className="forwarded">
      <p className="forwarded-label muted small">
        <Forward aria-hidden="true" /> <em>{t("common.forward.forwarded")}</em>
      </p>
      <div className="forwarded-body">
        {snap.content && (
          <div className="message-content">
            <Markdown text={snap.content} />
          </div>
        )}
        {snap.poll_question && <p className="muted with-icon"><ChartBar /> {snap.poll_question}</p>}
        <Attachments items={snap.attachments ?? []} />
        <p className="forwarded-source muted small">
          {where?.server ? (
            <>
              {where.server.name} › #{snap.channel_name ?? where.channel.name}
            </>
          ) : (
            snap.author && displayName(snap.author as never)
          )}{" "}
          · {formatDateTime(new Date(snap.created_at))}
          {canOpen && (
            <>
              {" · "}
              <button className="link" onClick={() => jump(snap.channel_id, snap.message_id)}>
                {t("common.forward.go_to")}
              </button>
            </>
          )}
        </p>
      </div>
    </div>
  );
}

interface Target {
  channel: Channel;
  label: string;
  sub?: string;
  serverId?: string;
}

/** Pick where to forward a message, with an optional note. */
export function ForwardModal({ message, onClose }: { message: Message; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);

  const targets = useMemo(() => {
    const out: Target[] = [];
    const meId = state.me?.id;
    for (const c of Object.values(state.dms).sort((a, b) => (BigInt(b.last_message_id ?? b.id) > BigInt(a.last_message_id ?? a.id) ? 1 : -1)))
      out.push({ channel: c, label: dmName(c, meId) });
    for (const s of Object.values(state.servers))
      for (const c of s.channels)
        if ((c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT) && has(s.permissions, Perm.SEND_MESSAGES))
          out.push({ channel: c, label: `#${c.name}`, sub: s.name, serverId: s.id });
    return out;
  }, [state.dms, state.servers, state.me?.id]);
  const q = query.trim().toLowerCase();
  const shown = targets.filter((x) => !q || x.label.toLowerCase().includes(q) || x.sub?.toLowerCase().includes(q)).slice(0, 50);

  const send = async () => {
    setSending(true);
    setError("");
    const forward = { channel_id: message.channel_id, message_id: message.id };
    try {
      for (const id of chosen) {
        await api("POST", `/channels/${id}/messages`, { forward });
        if (note.trim()) await api("POST", `/channels/${id}/messages`, { content: note.trim() });
      }
      onClose();
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
      setSending(false);
    }
  };

  return (
    <Modal title={t("common.forward.title")} onClose={onClose}>
      <div className="stack forward-modal">
        <input type="search" placeholder={t("common.forward.search")} aria-label={t("common.forward.search")} value={query} onChange={(e) => setQuery(e.target.value)} autoFocus />
        <ul className="forward-list" role="listbox" aria-multiselectable="true">
          {shown.map((x) => {
            const other = x.channel.recipients?.find((u) => u.id !== state.me?.id);
            const on = chosen.includes(x.channel.id);
            return (
              <li key={x.channel.id} role="option" aria-selected={on}>
                <label className={`forward-target ${on ? "on" : ""}`}>
                  {x.serverId ? <ServerIcon name={x.sub ?? ""} icon={state.servers[x.serverId]?.icon_url ?? null} size={28} /> : <Avatar user={other} size={28} />}
                  <span className="min0">
                    <span className="truncate">{x.label}</span>
                    {x.sub && <span className="muted small truncate">{x.sub}</span>}
                  </span>
                  <input type="checkbox" checked={on} onChange={() => setChosen((c) => (on ? c.filter((i) => i !== x.channel.id) : c.length < 5 ? [...c, x.channel.id] : c))} />
                </label>
              </li>
            );
          })}
          {!shown.length && <li className="muted center">{t("common.forward.none")}</li>}
        </ul>
        <div className="forward-preview">
          <ResultMessage message={message} />
        </div>
        <input placeholder={t("common.forward.note")} aria-label={t("common.forward.note")} value={note} maxLength={2000} onChange={(e) => setNote(e.target.value)} />
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row end">
          <button onClick={onClose}>{t("common.actions.cancel")}</button>
          <button className="primary" disabled={!chosen.length || sending} onClick={send}>
            {t("common.forward.send", { count: chosen.length })}
          </button>
        </div>
      </div>
    </Modal>
  );
}

/** The inbox: recent messages that mention you, across every server and DM. */
export function InboxButton() {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  return (
    <div className="pins-anchor">
      <button className={`icon-button inbox-button ${open ? "on" : ""}`} onClick={() => setOpen(!open)} aria-expanded={open} title={t("common.inbox.title")} aria-label={t("common.inbox.title")}>
        <Inbox />
      </button>
      {open && <InboxPopover onClose={() => setOpen(false)} />}
    </div>
  );
}

function InboxPopover({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const jump = useJump();
  const [items, setItems] = useState<Message[] | null>(null);
  const [wide, setWide] = useState(true);
  const [more, setMore] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  const load = (before?: string) =>
    api<Message[]>("GET", `/users/@me/mentions?everyone=${wide}${before ? `&before=${before}` : ""}`)
      .then((list) => {
        setItems((cur) => (before ? [...(cur ?? []), ...list] : list));
        setMore(list.length >= 25);
      })
      .catch(() => setItems([]));
  useEffect(() => {
    setItems(null);
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wide]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && !(e.target as Element).closest?.(".inbox-button") && onClose();
    window.addEventListener("keydown", key);
    window.addEventListener("mousedown", click);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("mousedown", click);
    };
  }, [onClose]);

  return (
    <div className="popover-panel pins-popover inbox-popover" ref={ref} role="dialog" aria-label={t("common.inbox.title")}>
      <header className="row">
        <h3 className="with-icon"><Inbox /> {t("common.inbox.mentions")}</h3>
        <label className="check small">
          <input type="checkbox" checked={wide} onChange={(e) => setWide(e.target.checked)} />
          {t("common.inbox.include_everyone")}
        </label>
      </header>
      <div className="popover-scroll">
        {items === null && <p className="muted center">{t("common.pins.loading")}</p>}
        {items?.length === 0 && (
          <div className="empty-state">
            <MailOpen aria-hidden="true" />
            <p>{t("common.inbox.empty")}</p>
          </div>
        )}
        <ul className="result-list">
          {items?.map((m) => {
            const where = findChannel(state, m.channel_id);
            return (
              <li key={m.id} className="result">
                {where?.server && (
                  <p className="muted small inbox-where">
                    {where.server.name} › #{where.channel.name}
                  </p>
                )}
                <ResultMessage message={m} />
                <div className="result-actions">
                  <button
                    onClick={() => {
                      jump(m.channel_id, m.id);
                      onClose();
                    }}
                  >
                    {t("common.pins.jump")}
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
        {more && items && (
          <button className="link center-block" onClick={() => load(items[items.length - 1].id)}>
            {t("common.inbox.more")}
          </button>
        )}
      </div>
    </div>
  );
}
