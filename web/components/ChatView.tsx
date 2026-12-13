"use client";

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, displayName, has, MessageType, Perm, timedOut, type Attachment, type Channel, type Message, type Server } from "@/lib/types";
import { formatClock, formatDateTime, hexColor, useSettings } from "@/lib/settings";
import { useProfile } from "./Profile";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Markdown } from "./Markdown";
import { Attachments, Embeds, formatSize } from "./MessageExtras";
import { AutoModAlert } from "./Moderation";
import { ReportModal } from "./ReportModal";
import { CreateThreadModal, ThreadsButton } from "./Threads";
import { MembersToggle, NavButton } from "./HeaderControls";
import { JoinMessage, openScreening } from "./Community";
import { dmName } from "./Sidebar";
import { VoiceView } from "./Voice";
import { useVoice } from "@/lib/voice";

const QUICK_REACTIONS = ["👍", "❤️", "😂", "🔥", "🎉", "😮"];
const PAGE = 50;

/** `embedded` renders just the messages and composer, for the thread side panel. */
export function ChatView({ channel, embedded = false }: { channel: Channel; embedded?: boolean }) {
  const { state, dispatch, setView } = useApp();
  const { t } = useT();
  const messages = state.messages[channel.id];
  const listRef = useRef<HTMLOListElement>(null);
  const stickToBottom = useRef(true);
  const [replyTo, setReplyTo] = useState<Message | null>(null);
  const [error, setError] = useState("");
  const [selecting, setSelecting] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const toggleSelected = (id: string) =>
    setSelected((cur) => {
      const next = new Set(cur);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const bulkDelete = async () => {
    if (!selected.size || !confirm(t("common.mod.delete_selected") + "?")) return;
    try {
      await api("POST", `/channels/${channel.id}/messages/bulk-delete`, { messages: Array.from(selected) });
      setSelected(new Set());
      setSelecting(false);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  const server = channel.server_id ? state.servers[channel.server_id] : null;
  const canManage = server ? has(server.permissions, Perm.MANAGE_MESSAGES) : false;
  const title = channel.server_id ? `#${channel.name}` : dmName(channel, state.me?.id);
  const threadable = !!server && (channel.type === ChannelType.TEXT || channel.type === ChannelType.ANNOUNCEMENT);
  const canThread = threadable && has(server?.permissions, Perm.CREATE_PUBLIC_THREADS);
  const [threadFrom, setThreadFrom] = useState<Message | null>(null);
  const openThread = (id: string) => server && setView({ kind: "server", serverId: server.id, channelId: channel.id, threadId: id });
  const voice = useVoice();
  const inCall = Object.values(state.voice).filter((v) => v.channel_id === channel.id);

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
    setSelecting(false);
    setSelected(new Set());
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
  const [dragging, setDragging] = useState(false);
  const [dropped, setDropped] = useState<File[]>([]);

  return (
    <section
      className={`chat ${embedded ? "embedded" : ""}`}
      aria-label={title}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("Files")) {
          e.preventDefault();
          setDragging(true);
        }
      }}
      onDragLeave={(e) => e.currentTarget === e.target && setDragging(false)}
      onDrop={(e) => {
        if (!e.dataTransfer.files.length) return;
        e.preventDefault();
        setDragging(false);
        setDropped(Array.from(e.dataTransfer.files));
      }}
    >
      {dragging && (
        <div className="drop-overlay" aria-hidden="true">
          {t("common.chat.drop_here", { channel: title })}
        </div>
      )}
      {!embedded && (
        <header className="chat-header">
          <NavButton />
          <h1>
            {channel.server_id && <span aria-hidden="true" className="muted">#</span>}
            {channel.server_id ? channel.name : title}
          </h1>
          {channel.topic && <p className="muted truncate">{channel.topic}</p>}
          {server && threadable && <ThreadsButton server={server} channel={channel} />}
          {channel.server_id && canManage && (
            <button className={`icon-button select-button ${selecting ? "on" : ""}`} onClick={() => { setSelecting(!selecting); setSelected(new Set()); }} title={t("common.mod.select")} aria-pressed={selecting} aria-label={t("common.mod.select")}>
              ☑️
            </button>
          )}
          {!channel.server_id && state.voiceEnabled && voice.channelId !== channel.id && (
            <button
              className="icon-button call-button"
              onClick={() => voice.join(channel.id)}
              disabled={voice.connecting}
              title={t("common.voice.call")}
              aria-label={t("common.voice.call")}
            >
              📞
            </button>
          )}
          {server && <MembersToggle />}
        </header>
      )}
      {!channel.server_id && voice.channelId === channel.id && (
        <div className="call-stage">
          <VoiceView channel={channel} title={title} />
        </div>
      )}
      {!channel.server_id && voice.channelId !== channel.id && inCall.length > 0 && (
        <div className="call-banner" role="status">
          <span>{t("common.voice.call_active")}</span>
          {state.voiceEnabled && (
            <button className="primary" onClick={() => voice.join(channel.id)} disabled={voice.connecting}>
              {t("common.voice.join_call")}
            </button>
          )}
        </div>
      )}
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
        {messages && !state.hasMore[channel.id] && !embedded && (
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
            server={server}
            onReply={() => setReplyTo(m)}
            onThread={canThread && !m.thread ? () => setThreadFrom(m) : undefined}
            onOpenThread={openThread}
            selecting={selecting}
            selected={selected.has(m.id)}
            onToggleSelect={() => toggleSelected(m.id)}
          />
        ))}
      </ol>
      {error && <p className="error" role="alert">{error}</p>}
      {selecting && (
        <div className="select-bar" role="toolbar">
          <span>{t("common.mod.selected", { count: selected.size })}</span>
          <button className="danger-bg" disabled={!selected.size} onClick={bulkDelete}>
            {t("common.mod.delete_selected")}
          </button>
          <button onClick={() => { setSelecting(false); setSelected(new Set()); }}>{t("common.mod.done_selecting")}</button>
        </div>
      )}
      <Composer
        channel={channel}
        title={title}
        replyTo={replyTo}
        clearReply={() => setReplyTo(null)}
        dropped={dropped}
        clearDropped={() => setDropped([])}
      />
      {threadFrom && (
        <CreateThreadModal
          channel={channel}
          message={threadFrom}
          onClose={() => setThreadFrom(null)}
          onCreated={(th) => {
            setThreadFrom(null);
            openThread(th.id);
          }}
        />
      )}
      <div className="typing" aria-live="polite">
        {typingNames.length > 0 && t("common.chat.typing", { count: typingNames.length, names: typingNames.slice(0, 3).join(", ") })}
      </div>
    </section>
  );
}

function sameGroup(a: Message | undefined, b: Message) {
  if (!a || a.author?.id !== b.author?.id || b.reply_to_id) return false;
  // System rows (joins, AutoMod alerts) never start a group.
  if ((a.type ?? 0) !== MessageType.DEFAULT) return false;
  return new Date(b.created_at).getTime() - new Date(a.created_at).getTime() < 7 * 60 * 1000;
}

function formatTime(iso: string) {
  const d = new Date(iso);
  const today = new Date().toDateString() === d.toDateString();
  return today ? formatClock(d) : formatDateTime(d);
}

function MessageRow({
  message: m,
  previous,
  all,
  mine,
  canManage,
  server,
  onReply,
  onThread,
  onOpenThread,
  selecting = false,
  selected = false,
  onToggleSelect,
}: {
  message: Message;
  previous?: Message;
  all: Message[];
  mine: boolean;
  canManage: boolean;
  server?: Server | null;
  onReply: () => void;
  onThread?: () => void;
  onOpenThread?: (id: string) => void;
  selecting?: boolean;
  selected?: boolean;
  onToggleSelect?: () => void;
}) {
  const { t } = useT();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(m.content);
  const [picker, setPicker] = useState(false);
  const [reporting, setReporting] = useState(false);
  const { state } = useApp();
  const { settings } = useSettings();
  const { openProfile } = useProfile();
  const grouped = !settings.compact && sameGroup(previous, m);
  const member = server && m.author ? state.members[server.id]?.find((x) => x.user.id === m.author!.id) : undefined;
  const topRole = server && member ? server.roles.filter((r) => member.roles.includes(r.id) && r.color).sort((a, b) => b.position - a.position)[0] : undefined;
  const showProfile = (e: React.MouseEvent) => m.author && openProfile(m.author, e, server ?? undefined);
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

  if (m.type === MessageType.MEMBER_JOIN) {
    return (
      <li className="message system">
        {selecting && <input type="checkbox" className="select-box" checked={selected} onChange={onToggleSelect} aria-label={t("common.mod.select")} />}
        <JoinMessage message={m} />
      </li>
    );
  }

  if (m.type === MessageType.AUTOMOD_ALERT) {
    return (
      <li className="message system">
        {selecting && <input type="checkbox" className="select-box" checked={selected} onChange={onToggleSelect} aria-label={t("common.mod.select")} />}
        <AutoModAlert message={m} />
      </li>
    );
  }

  return (
    // tabIndex lets a tap on touch screens focus the message and show its actions.
    <li
      tabIndex={-1}
      className={`message ${grouped && !selecting ? "grouped" : ""} ${m.pending ? "pending" : ""} ${selected ? "selected" : ""}`} aria-label={`${displayName(m.author)}: ${m.content}`}>
      {selecting && !m.pending && (
        <input type="checkbox" className="select-box" checked={selected} onChange={onToggleSelect} aria-label={t("common.mod.select")} />
      )}
      {m.reply_to_id && (
        <div className="reply-ref muted truncate">
          ↳ {replied ? <><strong>{displayName(replied.author)}</strong> {replied.content.slice(0, 100)}</> : "…"}
        </div>
      )}
      {!grouped && (
        <button className="avatar-button" onClick={showProfile} aria-label={displayName(m.author)} tabIndex={-1}>
          <Avatar user={m.author} size={40} />
        </button>
      )}
      <div className="message-body">
        {!grouped && (
          <div className="message-meta">
            <button className="author" onClick={showProfile} style={{ color: hexColor(topRole?.color) }}>
              {member?.nickname || displayName(m.author)}
            </button>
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
          m.content && (
            <div className="message-content">
              <Markdown text={m.content} />
              {m.edited_at && <span className="muted edited"> {t("common.chat.edited")}</span>}
            </div>
          )
        )}
        <Attachments items={m.attachments ?? []} />
        <Embeds items={m.embeds ?? []} />
        {m.thread && (
          <button className="thread-chip" onClick={() => onOpenThread?.(m.thread!.id)} title={t("common.threads.open")}>
            <span aria-hidden="true">🧵</span> <strong className="truncate">{m.thread.name}</strong>{" "}
            <span className="muted small">{t("common.threads.count", { count: m.thread.message_count })}</span>
          </button>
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
          {onThread && (
            <button onClick={onThread} aria-label={t("common.threads.start")} title={t("common.threads.start")}>
              🧵
            </button>
          )}
          {mine && (
            <button onClick={() => setEditing(true)} aria-label={t("common.chat.edit")} title={t("common.chat.edit")}>
              ✎
            </button>
          )}
          {!mine && (
            <button onClick={() => setReporting(true)} aria-label={t("common.chat.report")} title={t("common.chat.report")}>
              ⚑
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
      {reporting && <ReportModal targetType="message" targetId={m.id} onClose={() => setReporting(false)} />}
    </li>
  );
}

let uploadLimit: Promise<number> | null = null;
function maxUploadMb(): Promise<number> {
  uploadLimit ??= api<{ limits: { max_upload_mb: number } }>("GET", "/instance")
    .then((i) => i.limits.max_upload_mb)
    .catch(() => 25);
  return uploadLimit;
}

type Pending = { key: string; name: string; size: number; attachment?: Attachment; error?: string };

async function uploadFile(channelId: string, file: File): Promise<Attachment> {
  const form = new FormData();
  form.append("file", file, file.name);
  const res = await fetch(`/api/v1/channels/${channelId}/attachments`, {
    method: "POST",
    headers: { authorization: `Bearer ${localStorage.getItem("phoenix_token")}` },
    body: form,
  });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(json?.message ?? `Upload failed (${res.status})`);
  return json as Attachment;
}

function Composer({
  channel,
  title,
  replyTo,
  clearReply,
  dropped,
  clearDropped,
}: {
  channel: Channel;
  title: string;
  replyTo: Message | null;
  clearReply: () => void;
  dropped: File[];
  clearDropped: () => void;
}) {
  const { state, dispatch } = useApp();
  const { t } = useT();
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const lastTyping = useRef(0);
  const ref = useRef<HTMLTextAreaElement>(null);
  const isVoice = channel.type === ChannelType.VOICE;
  const [files, setFiles] = useState<Pending[]>([]);
  const fileInput = useRef<HTMLInputElement>(null);

  const addFiles = useCallback(
    async (list: File[]) => {
      const max = await maxUploadMb();
      for (const f of list.slice(0, 10)) {
        const key = `${Date.now()}-${Math.random()}`;
        if (f.size > max * 1024 * 1024) {
          setError(t("common.chat.too_big", { name: f.name, mb: max }));
          continue;
        }
        setFiles((cur) => [...cur, { key, name: f.name, size: f.size }]);
        uploadFile(channel.id, f)
          .then((a) => setFiles((cur) => cur.map((p) => (p.key === key ? { ...p, attachment: a } : p))))
          .catch((e) => setFiles((cur) => cur.map((p) => (p.key === key ? { ...p, error: String(e.message ?? e) } : p))));
      }
    },
    [channel.id, t],
  );

  useEffect(() => {
    if (dropped.length) {
      addFiles(dropped);
      clearDropped();
    }
  }, [dropped, addFiles, clearDropped]);

  useEffect(() => setFiles([]), [channel.id]);

  useEffect(() => {
    if (replyTo) ref.current?.focus();
  }, [replyTo]);

  const ready = files.filter((f) => f.attachment).map((f) => f.attachment!) as Attachment[];
  const busy = files.some((f) => !f.attachment && !f.error);

  const send = useCallback(async () => {
    const content = text.trim();
    if ((!content && !ready.length) || !state.me || busy) return;
    const attachments = ready;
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
        attachments,
        embeds: [],
        pending: true,
      },
    });
    setText("");
    setError("");
    setFiles([]);
    clearReply();
    try {
      await api("POST", `/channels/${channel.id}/messages`, {
        content,
        nonce,
        reply_to_id: replyTo?.id,
        attachment_ids: attachments.map((a) => a.id),
      });
    } catch (e) {
      dispatch({ type: "failed", channelId: channel.id, nonce });
      setText(content);
      setError(e instanceof ApiError ? e.message : String(e));
    }
  }, [text, ready, busy, state.me, channel.id, replyTo, dispatch, clearReply]);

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
  const myMember = channel.server_id ? state.servers[channel.server_id]?.member : null;
  if (myMember?.pending && channel.server_id && state.servers[channel.server_id]?.screening?.enabled) {
    return (
      <p className="composer muted timeout-notice" role="status">
        📜 {t("common.community.pending_composer")}{" "}
        <button className="link" onClick={() => openScreening(channel.server_id!)}>
          {t("common.community.read_rules")}
        </button>
      </p>
    );
  }
  if (timedOut(myMember)) {
    return (
      <p className="composer muted timeout-notice" role="status">
        ⏳ {t("common.mod.timed_out_composer", { date: new Date(myMember!.communication_disabled_until!).toLocaleString() })}
      </p>
    );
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
      {files.length > 0 && (
        <ul className="pending-files">
          {files.map((f) => (
            <li key={f.key} className={f.error ? "error" : ""}>
              <span className="truncate">
                {f.error ? `${f.name}: ${f.error}` : f.attachment ? f.name : t("common.chat.uploading", { name: f.name })}
              </span>
              <span className="muted">{formatSize(f.size)}</span>
              <button
                className="icon-button"
                onClick={() => setFiles((cur) => cur.filter((p) => p.key !== f.key))}
                aria-label={t("common.chat.remove_file", { name: f.name })}
              >
                ✕
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="composer-row">
      <button
        className="attach-button"
        onClick={() => fileInput.current?.click()}
        aria-label={t("common.chat.attach")}
        title={t("common.chat.attach")}
      >
        +
      </button>
      <input
        ref={fileInput}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          addFiles(Array.from(e.target.files ?? []));
          e.target.value = "";
        }}
      />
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
        onPaste={(e) => {
          const pasted = Array.from(e.clipboardData.files);
          if (pasted.length) {
            e.preventDefault();
            addFiles(pasted);
          }
        }}
      />
      </div>
    </div>
  );
}
