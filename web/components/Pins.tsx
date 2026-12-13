"use client";

import { useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { formatDateTime } from "@/lib/settings";
import { displayName, has, Perm, type Channel, type Message } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Markdown } from "./Markdown";
import { Paperclip, Pin, X } from "lucide-react";

/** Header button with a popover of pinned messages. */
export function PinsButton({ channel }: { channel: Channel }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const on = () => setOpen(true);
    window.addEventListener(`phoenix:open-pins:${channel.id}`, on);
    return () => window.removeEventListener(`phoenix:open-pins:${channel.id}`, on);
  }, [channel.id]);
  return (
    <div className="pins-anchor">
      <button className={`icon-button pins-button ${open ? "on" : ""}`} onClick={() => setOpen(!open)} aria-expanded={open} title={t("common.pins.title")} aria-label={t("common.pins.title")}>
        <Pin />
      </button>
      {open && <PinsPopover channel={channel} onClose={() => setOpen(false)} />}
    </div>
  );
}

export function openPins(channelId: string) {
  window.dispatchEvent(new Event(`phoenix:open-pins:${channelId}`));
}

function PinsPopover({ channel, onClose }: { channel: Channel; onClose: () => void }) {
  const { t } = useT();
  const { state, view, setView } = useApp();
  const [pins, setPins] = useState<Message[] | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const server = channel.server_id ? state.servers[channel.server_id] : null;
  const canManage = !server || has(server.permissions, Perm.MANAGE_MESSAGES);

  useEffect(() => {
    const load = () =>
      api<Message[]>("GET", `/channels/${channel.id}/pins`)
        .then(setPins)
        .catch(() => setPins([]));
    load();
    const on = (e: Event) => {
      const { t: name, d } = (e as CustomEvent<{ t: string; d: { channel_id: string } }>).detail;
      if (name === "CHANNEL_PINS_UPDATE" && d.channel_id === channel.id) load();
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [channel.id]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && !(e.target as Element).closest?.(".pins-button") && onClose();
    window.addEventListener("keydown", key);
    window.addEventListener("mousedown", click);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("mousedown", click);
    };
  }, [onClose]);

  const jump = (m: Message) => {
    if (view.kind === "server") setView({ ...view, channelId: channel.id, threadId: undefined, messageId: m.id });
    else setView({ kind: "home", dmId: channel.id, messageId: m.id });
    onClose();
  };

  return (
    <div className="popover-panel pins-popover" ref={ref} role="dialog" aria-label={t("common.pins.title")}>
      <header>
        <h3 className="with-icon"><Pin /> {t("common.pins.title")}</h3>
      </header>
      <div className="popover-scroll">
        {pins === null && <p className="muted center">{t("common.pins.loading")}</p>}
        {pins?.length === 0 && (
          <div className="empty-state">
            <Pin aria-hidden="true" />
            <p>{t("common.pins.empty")}</p>
          </div>
        )}
        <ul className="result-list">
          {pins?.map((m) => (
            <li key={m.id} className="result">
              <ResultMessage message={m} />
              <div className="result-actions">
                <button onClick={() => jump(m)}>{t("common.pins.jump")}</button>
                {canManage && (
                  <button className="danger" onClick={() => api("DELETE", `/channels/${channel.id}/pins/${m.id}`).catch(() => {})} aria-label={t("common.pins.unpin")} title={t("common.pins.unpin")}>
                    <X />
                  </button>
                )}
              </div>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

/** A message shown on its own, in pins and search results. */
export function ResultMessage({ message: m, channelName }: { message: Message; channelName?: string }) {
  return (
    <div className="result-message">
      <Avatar user={m.author} size={32} />
      <div className="min0">
        <div className="message-meta">
          <strong>{displayName(m.author)}</strong>
          {channelName && <span className="muted small">#{channelName}</span>}
          <time className="muted" dateTime={m.created_at}>
            {formatDateTime(new Date(m.created_at))}
          </time>
        </div>
        <div className="message-content">
          <Markdown text={m.content || m.forwarded?.content || (m.poll ? m.poll.question : "")} />
        </div>
        {m.attachments.length > 0 && <div className="muted small with-icon"><Paperclip /> {m.attachments.map((a) => a.filename).join(", ")}</div>}
      </div>
    </div>
  );
}
