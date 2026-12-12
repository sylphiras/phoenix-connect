"use client";

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, displayName, has, Perm, type Channel, type Message } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Markdown } from "./Markdown";
import { dmName } from "./Sidebar";

const QUICK_REACTIONS = ["👍", "❤️", "😂", "🔥", "🎉", "😮"];
const PAGE = 50;

export function ChatView({ channel }: { channel: Channel }) {
  const { state, dispatch } = useApp();
  const { t } = useT();
  const messages = state.messages[channel.id];
  const listRef = useRef<HTMLOListElement>(null);
  const stickToBottom = useRef(true);
  const [replyTo, setReplyTo] = useState<Message | null>(null);
  const [error, setError] = useState("");
  const server = channel.server_id ? state.servers[channel.server_id] : null;
  const canManage = server ? has(server.permissions, Perm.MANAGE_MESSAGES) : false;
  const title = channel.server_id ? `#${channel.name}` : dmName(channel, state.me?.id);

  // Load history the first time a channel is opened.
  useEffect(() => {
    if (state.messages[channel.id]) return;
    api<Message[]>("GET", `/channels/${channel.id}/messages?limit=${PAGE}`)
      .then((m) => dispatch({ type: "history", channelId: channel.id, messages: m, older: false, hasMore: m.length === PAGE }))
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channel.id]);

  useEffect(() => {
    setReplyTo(null);
    setError("");
    stickToBottom.current = true;
  }, [channel.id]);

  useLayoutEffect(() => {
    const el = listRef.current;
    if (el && stickToBottom.current) el.scrollTop = el.scrollHeight;
  }, [messages]);

  const loadOlder = async () => {
    if (!messages?.length) return;
    const el = listRef.current;
    const before = el?.scrollHeight ?? 0;
    const older = await api<Message[]>("GET", `/channels/${channel.id}/messages?limit=${PAGE}&before=${messages[0].id}`);
    dispatch({ type: "history", channelId: channel.id, messages: older, older: true, hasMore: older.length === PAGE });
    requestAnimationFrame(() => el && (el.scrollTop = el.scrollHeight - before));
  };

  const typingNames = Object.values(state.typing[channel.id] ?? {}).map((x) => x.username);

  return (
    <section className="chat" aria-label={title}>
      <header className="chat-header">
        <h1>
          {channel.server_id && <span aria-hidden="true" className="muted">#</span>}
          {channel.server_id ? channel.name : title}
        </h1>
        {channel.topic && <p className="muted truncate">{channel.topic}</p>}
      </header>
      <ol
        className="messages"
        ref={listRef}
        role="log"
        aria-live="polite"
        aria-relevant="additions"
        onScroll={(e) => {
          const el = e.currentTarget;
          stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
        }}
      >
        {messages && !state.hasMore[channel.id] && (
          <li className="channel-start">
            <h2>{channel.server_id ? t("common.chat.welcome", { channel: title }) : title}</h2>
            <p className="muted">
              {channel.server_id
                ? t("common.chat.welcome_hint")
                : t("common.chat.dm_welcome", { name: title })}
            </p>
          </li>
        )}
        {state.hasMore[channel.id] && (
          <li>
            <button className="link" onClick={loadOlder}>
              {t("common.chat.load_more")}
            </button>
          </li>
        )}
        {messages?.map((m, i) => (
          <MessageRow
            key={m.nonce ?? m.id}
            message={m}
            previous={messages[i - 1]}
            all={messages}
            mine={m.author?.id === state.me?.id}
            canManage={canManage}
            onReply={() => setReplyTo(m)}
          />
        ))}
      </ol>
      {error && <p className="error" role="alert">{error}</p>}
      <Composer channel={channel} title={title} replyTo={replyTo} clearReply={() => setReplyTo(null)} />
      <div className="typing" aria-live="polite">
        {typingNames.length > 0 && t("common.chat.typing", { count: typingNames.length, names: typingNames.slice(0, 3).join(", ") })}
      </div>
    </section>
  );
}

function sameGroup(a: Message | undefined, b: Message) {
  if (!a || a.author?.id !== b.author?.id || b.reply_to_id) return false;
  return new Date(b.created_at).getTime() - new Date(a.created_at).getTime() < 7 * 60 * 1000;
}

function formatTime(iso: string) {
  const d = new Date(iso);
  const today = new Date().toDateString() === d.toDateString();
  return today
    ? d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })
    : d.toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" });
}

function MessageRow({
  message: m,
  previous,
  all,
  mine,
  canManage,
  onReply,
}: {
  message: Message;
  previous?: Message;
  all: Message[];
  mine: boolean;
  canManage: boolean;
  onReply: () => void;
}) {
  const { t } = useT();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(m.content);
  const [picker, setPicker] = useState(false);
  const grouped = sameGroup(previous, m);
  const replied = m.reply_to_id ? all.find((x) => x.id === m.reply_to_id) : undefined;

  const react = (emoji: string, on: boolean) =>
    api(on ? "PUT" : "DELETE", `/channels/${m.channel_id}/messages/${m.id}/reactions/${encodeURIComponent(emoji)}/@me`).catch(() => {});

  const save = async () => {
    if (draft.trim() && draft !== m.content) {
      await api("PATCH", `/channels/${m.channel_id}/messages/${m.id}`, { content: draft }).catch(() => {});
    }
    setEditing(false);
  };

  const remove = () => {
    if (confirm(t("common.chat.delete") + "?")) api("DELETE", `/channels/${m.channel_id}/messages/${m.id}`).catch(() => {});
  };

  return (
    <li className={`message ${grouped ? "grouped" : ""} ${m.pending ? "pending" : ""}`} aria-label={`${displayName(m.author)}: ${m.content}`}>
      {m.reply_to_id && (
        <div className="reply-ref muted truncate">
          ↳ {replied ? <><strong>{displayName(replied.author)}</strong> {replied.content.slice(0, 100)}</> : "…"}
        </div>
      )}
      {!grouped && <Avatar user={m.author} size={40} />}
      <div className="message-body">
        {!grouped && (
          <div className="message-meta">
            <strong>{displayName(m.author)}</strong>
            {m.author?.badges.some((b) => b.id === "founder") && <span className="badge-chip" title={t("common.badges.founder")}>🔥</span>}
            <time dateTime={m.created_at} className="muted">
              {formatTime(m.created_at)}
            </time>
          </div>
        )}
        {editing ? (
          <div className="edit-box">
            <textarea
              value={draft}
              autoFocus
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  save();
                }
                if (e.key === "Escape") setEditing(false);
              }}
            />
            <div className="row">
              <button onClick={() => setEditing(false)}>{t("common.chat.cancel")}</button>
              <button className="primary" onClick={save}>
                {t("common.chat.save")}
              </button>
            </div>
          </div>
        ) : (
          <div className="message-content">
            <Markdown text={m.content} />
            {m.edited_at && <span className="muted edited"> {t("common.chat.edited")}</span>}
          </div>
        )}
        {m.reactions.length > 0 && (
          <div className="reactions">
            {m.reactions.map((r) => (
              <button
                key={r.emoji}
                className={`reaction ${r.me ? "me" : ""}`}
                aria-pressed={r.me}
                onClick={() => react(r.emoji, !r.me)}
              >
                {r.emoji} {r.count}
              </button>
            ))}
          </div>
        )}
      </div>
      {!m.pending && !editing && (
        <div className="message-actions" role="toolbar" aria-label="Message actions">
          <button onClick={() => setPicker(!picker)} aria-label={t("common.chat.react")} title={t("common.chat.react")}>
            ☺
          </button>
          <button onClick={onReply} aria-label={t("common.chat.reply")} title={t("common.chat.reply")}>
            ↩
          </button>
          {mine && (
            <button onClick={() => setEditing(true)} aria-label={t("common.chat.edit")} title={t("common.chat.edit")}>
              ✎
            </button>
          )}
          {(mine || canManage) && (
            <button onClick={remove} className="danger" aria-label={t("common.chat.delete")} title={t("common.chat.delete")}>
              🗑
            </button>
          )}
          {picker && (
            <div className="emoji-picker">
              {QUICK_REACTIONS.map((e) => (
                <button
                  key={e}
                  onClick={() => {
                    react(e, true);
                    setPicker(false);
                  }}
                >
                  {e}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </li>
  );
}

function Composer({
  channel,
  title,
  replyTo,
  clearReply,
}: {
  channel: Channel;
  title: string;
  replyTo: Message | null;
  clearReply: () => void;
}) {
  const { state, dispatch } = useApp();
  const { t } = useT();
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const lastTyping = useRef(0);
  const ref = useRef<HTMLTextAreaElement>(null);
  const isVoice = channel.type === ChannelType.VOICE;

  useEffect(() => {
    if (replyTo) ref.current?.focus();
  }, [replyTo]);

  const send = useCallback(async () => {
    const content = text.trim();
    if (!content || !state.me) return;
    const nonce = `${Date.now()}${Math.random().toString().slice(2, 8)}`;
    dispatch({
      type: "optimistic",
      message: {
        id: nonce,
        nonce,
        channel_id: channel.id,
        content,
        reply_to_id: replyTo?.id ?? null,
        edited_at: null,
        created_at: new Date().toISOString(),
        author: state.me,
        reactions: [],
        pending: true,
      },
    });
    setText("");
    setError("");
    clearReply();
    try {
      await api("POST", `/channels/${channel.id}/messages`, { content, nonce, reply_to_id: replyTo?.id });
    } catch (e) {
      dispatch({ type: "failed", channelId: channel.id, nonce });
      setText(content);
      setError(e instanceof ApiError ? e.message : String(e));
    }
  }, [text, state.me, channel.id, replyTo, dispatch, clearReply]);

  const onChange = (v: string) => {
    setText(v);
    if (v && Date.now() - lastTyping.current > 8000) {
      lastTyping.current = Date.now();
      api("POST", `/channels/${channel.id}/typing`).catch(() => {});
    }
  };

  const placeholder = useMemo(() => t("common.chat.placeholder", { channel: title }), [t, title]);

  if (isVoice) {
    return <p className="composer muted">{t("common.server.voice_soon")}</p>;
  }

  return (
    <div className="composer">
      {replyTo && (
        <div className="replying">
          <span>{t("common.chat.replying_to", { name: displayName(replyTo.author) })}</span>
          <button className="link" onClick={clearReply}>
            {t("common.chat.cancel")}
          </button>
        </div>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      <textarea
        ref={ref}
        rows={1}
        value={text}
        placeholder={placeholder}
        aria-label={placeholder}
        maxLength={4000}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            send();
          }
          if (e.key === "Escape") clearReply();
        }}
      />
    </div>
  );
}
