"use client";

import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, displayName, has, MessageFlag, MessageType, Perm, timedOut, type Attachment, type Channel, type Member, type Message, type Server, type User } from "@/lib/types";
import { formatClock, formatDateTime, hexColor, useSettings } from "@/lib/settings";
import { useProfile } from "./Profile";
import { EmojiPicker } from "./EmojiPicker";
import { loadEmoji, type EmojiGroup } from "@/lib/emoji";
import { openPins, PinsButton } from "./Pins";
import { ChannelNotifyButton } from "./Notify";
import { PollCreateModal, PollView } from "./Poll";
import { isVoiceMessage, VoiceMessagePlayer, VoiceRecordButton } from "./VoiceMessage";
import { recordingSupported } from "@/lib/recorder";
import { ForwardedView, ForwardModal, InboxButton } from "./Forward";
import { CustomEmojiImg } from "./Markdown";
import { allCustomEmoji, emojiUrl, parseReaction, reactionKey } from "@/lib/customEmoji";
import { SearchBox } from "./Search";
import { fromTokens, toTokens } from "@/lib/mentions";
import { mentionsMe } from "@/lib/store";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Markdown } from "./Markdown";
import { Attachments, Embeds, formatSize, isMediaOnly } from "./MessageExtras";
import { GifPicker, gifInfo, type Gif } from "./GifPicker";
import { AutoModAlert } from "./Moderation";
import { ReportModal } from "./ReportModal";
import { CreateThreadModal, ThreadsButton } from "./Threads";
import { MembersToggle, NavButton } from "./HeaderControls";
import { JoinMessage, openScreening, rulesPending } from "./Community";
import { onboardingPending, openOnboarding } from "./Onboarding";
import { dmName } from "./Sidebar";
import { VoiceView } from "./Voice";
import { useVoice } from "@/lib/voice";
import { ChartBar, CirclePlus, Sticker as StickerIcon, SquareSlash, CornerDownRight, Fingerprint, Flag, Forward, Hash, Hourglass, ListChecks, Megaphone, MessageSquareText, Paperclip, Pencil, Phone, Pin, Plus, Reply, ScrollText, Smile, SmilePlus, Sparkles, Trash2, Volume2, X } from "lucide-react";
import { Logo } from "./Logo";
import { StickerPicker, StickerView } from "./Expressions";
import { FollowButton } from "./Webhooks";
import { matchCommands, runCommand } from "@/lib/commands";

const QUICK_REACTIONS = ["👍", "❤️", "😂", "🔥", "🎉", "😮"];
const PAGE = 50;

/** `embedded` renders just the messages and composer, for the thread side panel. */
export function ChatView({ channel, embedded = false }: { channel: Channel; embedded?: boolean }) {
  const { state, dispatch, setView, view } = useApp();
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

  // Where I'd read up to when I opened the channel, for the "new messages" line.
  const [readMark, setReadMark] = useState<string | null>(() => state.readStates[channel.id]?.last_read_id ?? null);
  useEffect(() => {
    setReadMark(state.readStates[channel.id]?.last_read_id ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channel.id]);
  const settled = messages?.filter((m) => !m.pending);
  const lastId = settled?.[settled.length - 1]?.id;
  const lastMine = settled?.[settled.length - 1]?.author?.id === state.me?.id;
  useEffect(() => {
    if (lastMine) setReadMark(null);
  }, [lastMine, lastId]);
  const firstNew =
    readMark && messages ? messages.findIndex((m) => !m.pending && (m.type ?? 0) === 0 && m.author?.id !== state.me?.id && BigInt(m.id) > BigInt(readMark)) : -1;

  // Mark the channel read while you're looking at it.
  const [visible, setVisible] = useState(true);
  useEffect(() => {
    const on = () => setVisible(document.visibilityState === "visible");
    document.addEventListener("visibilitychange", on);
    return () => document.removeEventListener("visibilitychange", on);
  }, []);
  const rs = state.readStates[channel.id];
  useEffect(() => {
    if (!lastId || !visible) return;
    if (rs && BigInt(rs.last_read_id) >= BigInt(lastId) && !rs.mention_count) return;
    const timer = setTimeout(() => {
      dispatch({ type: "dispatch", t: "MESSAGE_ACK", d: { channel_id: channel.id, message_id: lastId } });
      api("POST", `/channels/${channel.id}/messages/${lastId}/ack`).catch(() => {});
    }, 500);
    return () => clearTimeout(timer);
  }, [lastId, visible, rs, channel.id, dispatch]);

  // Jump to a message (from pins, search, or a reply): load older pages until it's here.
  const jumpChannel = view.kind === "server" ? (view.threadId ?? view.channelId) : view.kind === "home" ? view.dmId : undefined;
  const jumpTo = view.kind !== "discover" && jumpChannel === channel.id ? view.messageId : undefined;
  const loaded = !!messages;
  useEffect(() => {
    if (!jumpTo || !loaded) return;
    let cancelled = false;
    (async () => {
      let list = state.messages[channel.id] ?? [];
      let found = list.some((m) => m.id === jumpTo);
      for (let page = 0; !found && list.length && page < 20 && !cancelled; page++) {
        const older = await api<Message[]>("GET", `/channels/${channel.id}/messages?limit=100&before=${list[0].id}`).catch(() => []);
        dispatch({ type: "history", channelId: channel.id, messages: older, older: true, hasMore: older.length === 100 });
        if (!older.length) break;
        found = older.some((m) => m.id === jumpTo);
        list = older;
      }
      if (cancelled) return;
      stickToBottom.current = false;
      setTimeout(() => {
        const el = document.getElementById(`msg-${jumpTo}`);
        el?.scrollIntoView({ block: "center" });
        el?.classList.add("flash");
        setTimeout(() => el?.classList.remove("flash"), 2200);
      }, 50);
      setView({ ...view, messageId: undefined } as typeof view);
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jumpTo, loaded, channel.id]);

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
          {channel.type === ChannelType.ANNOUNCEMENT && channel.server_id && <FollowButton channel={channel} />}
          <ChannelNotifyButton channel={channel} />
          <PinsButton channel={channel} />
          <InboxButton />
          {channel.server_id && canManage && (
            <button className={`icon-button select-button ${selecting ? "on" : ""}`} onClick={() => { setSelecting(!selecting); setSelected(new Set()); }} title={t("common.mod.select")} aria-pressed={selecting} aria-label={t("common.mod.select")}>
              <ListChecks />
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
              <Phone />
            </button>
          )}
          {server && <MembersToggle />}
          <SearchBox channel={channel} />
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
          <Fragment key={m.nonce ?? m.id}>
          {i > 0 && new Date(m.created_at).toDateString() !== new Date(messages[i - 1].created_at).toDateString() && (
            <li className="date-divider" role="separator">
              <span>{new Date(m.created_at).toLocaleDateString(undefined, { dateStyle: "long" })}</span>
            </li>
          )}
          {i === firstNew && (
            <li className="new-divider" role="separator">
              <span>{t("common.unread.new")}</span>
            </li>
          )}
          <MessageRow
            message={m}
            previous={messages[i - 1]}
            all={messages}
            mine={m.author?.id === state.me?.id}
            canManage={canManage}
            server={server}
            onJump={(id) => setView({ ...view, messageId: id } as typeof view)}
            onReply={() => setReplyTo(m)}
            onThread={canThread && !m.thread ? () => setThreadFrom(m) : undefined}
            onOpenThread={openThread}
            selecting={selecting}
            selected={selected.has(m.id)}
            onToggleSelect={() => toggleSelected(m.id)}
          />
          </Fragment>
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
  onJump,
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
  onJump?: (messageId: string) => void;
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
  const [fullPicker, setFullPicker] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [forwarding, setForwarding] = useState(false);
  const { state } = useApp();
  const { settings } = useSettings();
  const { openProfile } = useProfile();
  const grouped = !settings.compact && sameGroup(previous, m);
  const member = server && m.author ? state.members[server.id]?.find((x) => x.user.id === m.author!.id) : undefined;
  const topRole = server && member ? server.roles.filter((r) => member.roles.includes(r.id) && r.color).sort((a, b) => b.position - a.position)[0] : undefined;
  const isBot = !!m.author?.bot;
  const showProfile = (e: React.MouseEvent) => m.author && !isBot && openProfile(m.author, e, server ?? undefined);
  const replied = m.reply_to_id ? all.find((x) => x.id === m.reply_to_id) : undefined;

  const [superMode, setSuperMode] = useState(false);
  const react = (emoji: string, on: boolean, burst = false) =>
    api(on ? "PUT" : "DELETE", `/channels/${m.channel_id}/messages/${m.id}/reactions/${encodeURIComponent(emoji)}/@me${burst ? "?type=1" : ""}`).catch(() => {});
  const channel = server?.channels.find((c) => c.id === m.channel_id);
  const canPublish =
    channel?.type === ChannelType.ANNOUNCEMENT && !m.pending && (mine || canManage) && !((m.flags ?? 0) & (MessageFlag.CROSSPOSTED | MessageFlag.IS_CROSSPOST));
  const publish = () => api("POST", `/channels/${m.channel_id}/messages/${m.id}/crosspost`).catch(() => {});

  const people = server ? (state.members[server.id] ?? []).map((x) => x.user) : (state.dms[m.channel_id]?.recipients ?? []);
  const startEdit = () => {
    setDraft(fromTokens(m.content, state, server));
    setEditing(true);
  };
  const save = async () => {
    const content = toTokens(draft, state, server, people, new Map());
    if (draft.trim() && content !== m.content) {
      await api("PATCH", `/channels/${m.channel_id}/messages/${m.id}`, { content }).catch(() => {});
    }
    setEditing(false);
  };
  useEffect(() => {
    if (!mine) return;
    const on = (e: Event) => (e as CustomEvent<string>).detail === m.id && startEdit();
    window.addEventListener("phoenix:edit", on);
    return () => window.removeEventListener("phoenix:edit", on);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mine, m.id, m.content]);
  const canPin = !server || canManage;
  const togglePin = () => api(m.pinned ? "DELETE" : "PUT", `/channels/${m.channel_id}/pins/${m.id}`).catch(() => {});

  const remove = () => {
    if (confirm(t("common.chat.delete") + "?")) api("DELETE", `/channels/${m.channel_id}/messages/${m.id}`).catch(() => {});
  };

  if (m.type === MessageType.PIN) {
    return (
      <li className="message system" id={`msg-${m.id}`}>
        {selecting && <input type="checkbox" className="select-box" checked={selected} onChange={onToggleSelect} aria-label={t("common.mod.select")} />}
        <div className="join-message pin-message">
          <Pin aria-hidden="true" />
          <span>
            <strong>{displayName(m.author)}</strong> {t("common.pins.pinned_a")}{" "}
            <button className="link" onClick={() => m.reply_to_id && onJump?.(m.reply_to_id)}>
              {t("common.pins.a_message")}
            </button>{" "}
            {t("common.pins.to_channel")}{" "}
            <button className="link" onClick={() => openPins(m.channel_id)}>
              {t("common.pins.see_all")}
            </button>
          </span>
          <time className="muted" dateTime={m.created_at}>
            {formatTime(m.created_at)}
          </time>
        </div>
      </li>
    );
  }

  if (m.type === MessageType.MEMBER_JOIN) {
    return (
      <li className="message system" id={`msg-${m.id}`}>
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
      id={`msg-${m.id}`}
      className={`message ${grouped && !selecting ? "grouped" : ""} ${m.pending ? "pending" : ""} ${selected ? "selected" : ""} ${mentionsMe(state, m) ? "mentioned" : ""}`} aria-label={`${displayName(m.author)}: ${m.content}`}>
      {selecting && !m.pending && (
        <input type="checkbox" className="select-box" checked={selected} onChange={onToggleSelect} aria-label={t("common.mod.select")} />
      )}
      {m.reply_to_id && (
        <button className="reply-ref muted truncate" onClick={() => m.reply_to_id && onJump?.(m.reply_to_id)}>
          <CornerDownRight aria-hidden="true" /> {replied ? <><strong>{displayName(replied.author)}</strong> {fromTokens(replied.content, state, server).slice(0, 100)}</> : "…"}
        </button>
      )}
      {!grouped && (
        <button className="avatar-button" onClick={showProfile} aria-label={displayName(m.author)} tabIndex={-1}>
          <Avatar user={m.author} size={40} src={member?.avatar_url} />
        </button>
      )}
      {grouped && (
        <time className="hover-time muted" dateTime={m.created_at} title={formatDateTime(new Date(m.created_at))}>
          {formatClock(new Date(m.created_at))}
        </time>
      )}
      <div className="message-body">
        {!grouped && (
          <div className="message-meta">
            <button className="author" onClick={showProfile} style={{ color: hexColor(topRole?.color) }}>
              {member?.nickname || displayName(m.author)}
            </button>
            {isBot && ((m.flags ?? 0) & MessageFlag.IS_CROSSPOST ? (
              <span className="app-tag" title={t("common.follow.tag_hint")}>{t("common.follow.tag")}</span>
            ) : (
              <span className="app-tag" title={t("common.webhooks.tag_hint")}>{t("common.webhooks.tag")}</span>
            ))}
            {m.author?.badges?.some((b) => b.id === "founder") && <span className="badge-chip" title={t("common.badges.founder")}><Logo size={14} /></span>}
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
            <div className={`message-content ${isMediaOnly(m.content, m.embeds) ? "media-only-link" : ""}`}>
              <Markdown text={m.content} jumbo />
              {m.edited_at && <span className="muted edited"> {t("common.chat.edited")}</span>}
              {((m.flags ?? 0) & MessageFlag.CROSSPOSTED) > 0 && <span className="muted edited"> {t("common.follow.published")}</span>}
            </div>
          )
        )}
        {m.sticker_items?.map((st) => <StickerView key={st.id} item={st} />)}
        {m.forwarded && <ForwardedView snap={m.forwarded} />}
        {m.poll && <PollView message={m} canEnd={mine || canManage} />}
        {isVoiceMessage(m) ? <VoiceMessagePlayer message={m} /> : <Attachments items={m.attachments ?? []} />}
        <Embeds items={m.embeds ?? []} />
        {m.thread && (
          <button className="thread-chip" onClick={() => onOpenThread?.(m.thread!.id)} title={t("common.threads.open")}>
            <MessageSquareText aria-hidden="true" /> <strong className="truncate">{m.thread.name}</strong>{" "}
            <span className="muted small">{t("common.threads.count", { count: m.thread.message_count })}</span>
          </button>
        )}
        {m.reactions.length > 0 && (
          <div className="reactions">
            {m.reactions.flatMap((r) => {
              const custom = parseReaction(r.emoji);
              const face = custom ? <CustomEmojiImg name={custom.name} id={custom.id} /> : r.emoji;
              const title = custom ? `:${custom.name}:` : undefined;
              const pills = [];
              if ((r.burst_count ?? 0) > 0)
                pills.push(
                  <button
                    key={`${r.emoji}-super`}
                    className={`reaction super ${r.me_burst ? "me" : ""}`}
                    aria-pressed={!!r.me_burst}
                    onClick={() => react(r.emoji, !r.me_burst, true)}
                    title={`${title ?? r.emoji} · ${t("common.reactions.super")}`}
                  >
                    <span className="burst" key={r.burst_count} />
                    <Sparkles className="super-icon" aria-hidden="true" />
                    <span className="emoji-wrap" key={`e${r.burst_count}`}>{face}</span> {r.burst_count}
                  </button>,
                );
              if (r.count > 0)
                pills.push(
                  <button key={r.emoji} className={`reaction ${r.me ? "me" : ""}`} aria-pressed={r.me} onClick={() => react(r.emoji, !r.me)} title={title}>
                    {face} {r.count}
                  </button>,
                );
              return pills;
            })}
          </div>
        )}
      </div>
      {!m.pending && !editing && (
        <div className={`message-actions ${fullPicker || picker ? "open" : ""}`} role="toolbar" aria-label="Message actions">
          <button onClick={() => setPicker(!picker)} aria-label={t("common.chat.react")} title={t("common.chat.react")}>
            <SmilePlus />
          </button>
          <button onClick={onReply} aria-label={t("common.chat.reply")} title={t("common.chat.reply")}>
            <Reply />
          </button>
          {canPublish && (
            <button onClick={publish} aria-label={t("common.follow.publish")} title={t("common.follow.publish")}>
              <Megaphone />
            </button>
          )}
          {onThread && (
            <button onClick={onThread} aria-label={t("common.threads.start")} title={t("common.threads.start")}>
              <MessageSquareText />
            </button>
          )}
          {!m.pending && (m.type ?? 0) === 0 && (
            <button onClick={() => setForwarding(true)} aria-label={t("common.forward.action")} title={t("common.forward.action")}>
              <Forward />
            </button>
          )}
          {mine && !m.poll && !m.forwarded && !isVoiceMessage(m) && !m.sticker_items?.length && (
            <button onClick={startEdit} aria-label={t("common.chat.edit")} title={t("common.chat.edit")}>
              <Pencil />
            </button>
          )}
          {canPin && (m.type ?? 0) === 0 && (
            <button onClick={togglePin} className={m.pinned ? "on" : ""} aria-label={t(m.pinned ? "common.pins.unpin" : "common.pins.pin")} title={t(m.pinned ? "common.pins.unpin" : "common.pins.pin")}>
              <Pin />
            </button>
          )}
          {settings.developer_mode && (
            <button onClick={() => navigator.clipboard?.writeText(m.id).catch(() => {})} aria-label={t("common.advanced.copy_id")} title={t("common.advanced.copy_id")}>
              <Fingerprint />
            </button>
          )}
          {!mine && (
            <button onClick={() => setReporting(true)} aria-label={t("common.chat.report")} title={t("common.chat.report")}>
              <Flag />
            </button>
          )}
          {(mine || canManage) && (
            <button onClick={remove} className="danger" aria-label={t("common.chat.delete")} title={t("common.chat.delete")}>
              <Trash2 />
            </button>
          )}
          {picker && (
            <div className="emoji-picker">
              {QUICK_REACTIONS.map((e) => (
                <button
                  key={e}
                  onClick={() => {
                    react(e, true, superMode);
                    setPicker(false);
                  }}
                >
                  {e}
                </button>
              ))}
              <button onClick={() => { setPicker(false); setFullPicker(true); }} aria-label={t("common.emoji.more")} title={t("common.emoji.more")}>
                <Plus />
              </button>
              <button
                className={`super-toggle ${superMode ? "on" : ""}`}
                aria-pressed={superMode}
                onClick={() => setSuperMode(!superMode)}
                aria-label={t("common.reactions.super_toggle")}
                title={t("common.reactions.super_toggle")}
              >
                <Sparkles />
              </button>
            </div>
          )}
          {fullPicker && (
            <EmojiPicker
              className="reaction-picker"
              onClose={() => setFullPicker(false)}
              onPick={(e) => {
                react(reactionKey(e), true, superMode);
                setFullPicker(false);
              }}
            />
          )}
        </div>
      )}
      {reporting && <ReportModal targetType="message" targetId={m.id} onClose={() => setReporting(false)} />}
      {forwarding && <ForwardModal message={m} onClose={() => setForwarding(false)} />}
    </li>
  );
}

interface Suggestion {
  key: string;
  /** What goes in the text box. */
  label: string;
  /** What gets sent. */
  token: string;
  title: string;
  sub?: string;
  icon?: React.ReactNode;
  img?: string;
  color?: number;
  user?: User;
}

let uploadLimit: Promise<number> | null = null;
function maxUploadMb(): Promise<number> {
  // The server checks the exact limit (it's higher with Phoenix Plus or in servers with Flares).
  uploadLimit ??= api<{ limits: { max_upload_mb: number; max_upload_mb_any?: number } }>("GET", "/instance")
    .then((i) => i.limits.max_upload_mb_any ?? i.limits.max_upload_mb)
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

  // Mentions: @people, @roles, and #channels, with suggestions as you type.
  const server = channel.server_id ? state.servers[channel.server_id] : null;
  const picked = useRef(new Map<string, string>());
  const [caret, setCaret] = useState(0);
  const [sel, setSel] = useState(0);
  const [dismissed, setDismissed] = useState(false);
  const members = server ? state.members[server.id] : undefined;
  useEffect(() => {
    if (server && !members)
      api<Member[]>("GET", `/servers/${server.id}/members?limit=1000`)
        .then((m) => dispatch({ type: "members", serverId: server.id, members: m }))
        .catch(() => {});
  }, [server, members, dispatch]);
  const people = useMemo(
    () => (server ? (members ?? []).map((m) => m.user) : (channel.recipients ?? [])).filter((u) => u.id !== state.me?.id),
    [server, members, channel.recipients, state.me?.id],
  );
  const trigger = /(^|\s)([@#:])([^\s@#:]{0,32})$/.exec(text.slice(0, caret));
  const [emojiData, setEmojiData] = useState<EmojiGroup[] | null>(null);
  const wantsEmoji = trigger?.[2] === ":" && trigger[3].length >= 2;
  useEffect(() => {
    if (wantsEmoji && !emojiData) loadEmoji().then(setEmojiData);
  }, [wantsEmoji, emojiData]);
  const [emojiOpen, setEmojiOpen] = useState(false);
  const [stickerOpen, setStickerOpen] = useState(false);
  useEffect(() => {
    const on = (e: Event) => {
      const what = (e as CustomEvent<string>).detail;
      if (what === "emoji") setEmojiOpen((o) => !o);
      if (what === "sticker") setStickerOpen((o) => !o);
    };
    window.addEventListener("phoenix:composer", on);
    return () => window.removeEventListener("phoenix:composer", on);
  }, []);
  const [gifOpen, setGifOpen] = useState(false);
  const [gifs, setGifs] = useState<{ enabled: boolean; provider: string } | null>(null);
  useEffect(() => {
    gifInfo().then(setGifs);
  }, []);
  const [plusOpen, setPlusOpen] = useState(false);
  const [pollOpen, setPollOpen] = useState(false);
  const [recording, setRecording] = useState(false);
  const [canRecord, setCanRecord] = useState(false);
  useEffect(() => setCanRecord(recordingSupported()), []);
  useEffect(() => {
    if (!plusOpen) return;
    const close = (e: MouseEvent) => !(e.target as Element).closest?.(".attach-anchor") && setPlusOpen(false);
    const key = (e: KeyboardEvent) => e.key === "Escape" && setPlusOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", key);
    };
  }, [plusOpen]);
  const slash = !dismissed && /^\/[\w]*$/.test(text.slice(0, caret)) && caret === text.length ? text.slice(1, caret) : null;
  const commands = useMemo(() => (slash === null ? [] : matchCommands(slash, !!server)), [slash, server]);
  const suggestions = useMemo((): Suggestion[] => {
    if (commands.length)
      return commands.map((c) => ({ key: c.name, label: `/${c.name}`, token: `/${c.name}`, icon: <SquareSlash />, title: `/${c.name}`, sub: t(`common.commands.${c.name}`) }));
    if (!trigger || dismissed) return [];
    const [, , kind, q] = trigger;
    const query = q.toLowerCase();
    const hit = (...names: (string | null | undefined)[]) => names.some((n) => n?.toLowerCase().includes(query));
    if (kind === ":") {
      if (query.length < 2) return [];
      const out: Suggestion[] = [];
      for (const { emojis } of allCustomEmoji(state, server))
        for (const e of emojis)
          if (e.name.toLowerCase().includes(query) && out.length < 5 && !out.some((o) => o.label === `:${e.name}:`))
            out.push({ key: e.id, label: `:${e.name}:`, token: `:${e.name}:`, img: emojiUrl(e.id), title: `:${e.name}:` });
      if (!emojiData) return out;
      for (const g of emojiData)
        for (const e of g.emojis) {
          if (e.slug.startsWith(query) || (query.length >= 3 && e.slug.includes(query))) out.push({ key: e.slug, label: e.emoji, token: e.emoji, icon: e.emoji, title: `:${e.slug}:` });
          if (out.length >= 10) return out;
        }
      return out;
    }
    if (kind === "#") {
      if (!server) return [];
      return server.channels
        .filter((c) => c.type !== ChannelType.CATEGORY && hit(c.name))
        .slice(0, 8)
        .map((c) => ({ key: c.id, label: `#${c.name}`, token: `<#${c.id}>`, icon: c.type === ChannelType.VOICE ? <Volume2 /> : <Hash />, title: c.name ?? "" }));
    }
    const out: Suggestion[] = [];
    for (const u of people) {
      const nick = members?.find((m) => m.user.id === u.id)?.nickname;
      if (hit(u.username, u.display_name, nick)) out.push({ key: u.id, label: `@${u.username}`, token: `<@${u.id}>`, user: u, title: nick || displayName(u), sub: u.username });
      if (out.length >= 8) break;
    }
    if (server) {
      const everyone = has(server.permissions, Perm.MENTION_EVERYONE);
      for (const r of server.roles) {
        if (r.id === server.id || !(r.mentionable || everyone) || !hit(r.name)) continue;
        out.push({ key: r.id, label: `@${r.name}`, token: `<@&${r.id}>`, icon: "@", title: r.name, color: r.color });
      }
      if (everyone)
        for (const k of ["everyone", "here"])
          if (k.startsWith(query)) out.push({ key: k, label: `@${k}`, token: `@${k}`, icon: <Megaphone />, title: `@${k}`, sub: t(`common.mentions.${k}`) });
    }
    return out.slice(0, 10);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [trigger?.[0], dismissed, people, server, members, t, emojiData, state.servers, commands]);
  useEffect(() => setSel(0), [suggestions.length]);
  const choose = (sug: Suggestion) => {
    if (commands.length) {
      const next = `${sug.label} `;
      setText(next);
      setCaret(next.length);
      requestAnimationFrame(() => {
        ref.current?.focus();
        ref.current?.setSelectionRange(next.length, next.length);
      });
      return;
    }
    if (!trigger) return;
    const start = caret - trigger[0].length + trigger[1].length;
    const next = text.slice(0, start) + sug.label + " " + text.slice(caret);
    if (sug.label !== sug.token) picked.current.set(sug.label, sug.token);
    setText(next);
    const pos = start + sug.label.length + 1;
    setCaret(pos);
    requestAnimationFrame(() => {
      ref.current?.focus();
      ref.current?.setSelectionRange(pos, pos);
    });
  };

  const sendSticker = async (stickerId: string) => {
    setError("");
    try {
      await api("POST", `/channels/${channel.id}/messages`, { sticker_ids: [stickerId], reply_to_id: replyTo?.id });
      clearReply();
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };

  const send = useCallback(async () => {
    let raw = text.trim();
    const cmd = /^\/(\w+)(?:\s+([\s\S]*))?$/.exec(raw);
    if (cmd) {
      const result = await runCommand(cmd[1].toLowerCase(), cmd[2] ?? "", { channel, server, openPoll: () => setPollOpen(true) });
      if (result.error) {
        setError(t(result.error, result.vars));
        return;
      }
      if (result.handled) {
        setText("");
        setError("");
        return;
      }
      if (result.content !== undefined) raw = result.content;
    }
    const content = toTokens(raw, state, server, people, picked.current);
    picked.current = new Map();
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, ready, busy, state.me, channel.id, replyTo, dispatch, clearReply, server, people, t]);

  // Picking a GIF sends it right away, as a link that shows as the GIF itself.
  const sendGif = async (g: Gif) => {
    if (!state.me) return;
    const nonce = `${Date.now()}${Math.random().toString().slice(2, 8)}`;
    dispatch({
      type: "optimistic",
      message: {
        id: nonce,
        nonce,
        channel_id: channel.id,
        content: g.url,
        reply_to_id: replyTo?.id ?? null,
        edited_at: null,
        created_at: new Date().toISOString(),
        author: state.me,
        reactions: [],
        attachments: [],
        embeds: [{ type: "gif", url: g.url, image: g.preview, width: g.width, height: g.height }],
        pending: true,
      },
    });
    clearReply();
    try {
      await api("POST", `/channels/${channel.id}/messages`, { content: g.url, nonce, reply_to_id: replyTo?.id });
    } catch (e) {
      dispatch({ type: "failed", channelId: channel.id, nonce });
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };

  const onChange = (v: string, pos: number) => {
    setText(v);
    setCaret(pos);
    setDismissed(false);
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
  const myServer = channel.server_id ? state.servers[channel.server_id] : undefined;
  if (myServer && rulesPending(myServer)) {
    return (
      <p className="composer muted timeout-notice" role="status">
        <ScrollText /> {t("common.community.pending_composer")}{" "}
        <button className="link" onClick={() => openScreening(channel.server_id!)}>
          {t("common.community.read_rules")}
        </button>
      </p>
    );
  }
  if (myServer && onboardingPending(myServer)) {
    return (
      <p className="composer muted timeout-notice" role="status">
        <ListChecks /> {t("common.onboarding.pending_composer")}{" "}
        <button className="link" onClick={() => openOnboarding(myServer.id)}>
          {t("common.onboarding.finish_link")}
        </button>
      </p>
    );
  }
  if (timedOut(myMember)) {
    return (
      <p className="composer muted timeout-notice" role="status">
        <Hourglass /> {t("common.mod.timed_out_composer", { date: new Date(myMember!.communication_disabled_until!).toLocaleString() })}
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
                <X />
              </button>
            </li>
          ))}
        </ul>
      )}
      {suggestions.length > 0 && (
        <ul className="autocomplete" id="composer-suggestions" role="listbox" aria-label={t("common.mentions.suggestions")}>
          <li className="autocomplete-title" aria-hidden="true">
            {commands.length ? t("common.commands.title") : trigger?.[2] === "#" ? t("common.mentions.channels") : trigger?.[2] === ":" ? t("common.emoji.title") : t("common.mentions.members")}
          </li>
          {suggestions.map((sug, i) => (
            <li key={sug.key} role="option" aria-selected={i === sel}>
              <button
                className={i === sel ? "active" : ""}
                onMouseDown={(e) => e.preventDefault()}
                onMouseEnter={() => setSel(i)}
                onClick={() => choose(sug)}
              >
                {sug.user ? <Avatar user={sug.user} size={24} /> : sug.img ? <img src={sug.img} alt="" className="custom-emoji autocomplete-icon" /> : <span className="autocomplete-icon" style={sug.color ? { color: hexColor(sug.color) } : undefined}>{sug.icon}</span>}
                <span className="truncate">{sug.title}</span>
                {sug.sub && <span className="muted small truncate">{sug.sub}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className={`composer-row ${recording ? "recording" : ""}`}>
      <div className="attach-anchor">
        <button className="attach-button" onClick={() => setPlusOpen(!plusOpen)} aria-label={t("common.chat.more")} title={t("common.chat.more")} aria-expanded={plusOpen} aria-haspopup="menu">
          <CirclePlus />
        </button>
        {plusOpen && (
          <ul className="menu plus-menu" role="menu" onClick={() => setPlusOpen(false)}>
            <li role="none">
              <button role="menuitem" onClick={() => fileInput.current?.click()}>
                <Paperclip aria-hidden="true" /> {t("common.chat.attach")}
              </button>
            </li>
            <li role="none">
              <button role="menuitem" onClick={() => setPollOpen(true)}>
                <ChartBar aria-hidden="true" /> {t("common.poll.create")}
              </button>
            </li>
          </ul>
        )}
      </div>
      {pollOpen && <PollCreateModal channel={channel} onClose={() => setPollOpen(false)} />}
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
        data-composer=""
        rows={1}
        value={text}
        placeholder={placeholder}
        aria-label={placeholder}
        maxLength={4000}
        onChange={(e) => onChange(e.target.value, e.target.selectionStart)}
        onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
        aria-autocomplete="list"
        aria-controls={suggestions.length ? "composer-suggestions" : undefined}
        onKeyDown={(e) => {
          if (suggestions.length) {
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setSel((i) => (i + (e.key === "ArrowDown" ? 1 : suggestions.length - 1)) % suggestions.length);
              return;
            }
            if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
              e.preventDefault();
              choose(suggestions[sel]);
              return;
            }
            if (e.key === "Escape") {
              e.preventDefault();
              setDismissed(true);
              return;
            }
          }
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            send();
          }
          if (e.key === "ArrowUp" && !text && !e.shiftKey && !e.altKey) {
            const list = state.messages[channel.id] ?? [];
            const last = [...list].reverse().find((m) => m.author?.id === state.me?.id && !m.pending && (m.type ?? 0) === 0 && !m.poll && !m.forwarded && !m.sticker_items?.length && !isVoiceMessage(m));
            if (last) {
              e.preventDefault();
              window.dispatchEvent(new CustomEvent("phoenix:edit", { detail: last.id }));
            }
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
      {gifs?.enabled && (
        <button className="gif-button" onClick={() => setGifOpen(!gifOpen)} aria-label={t("common.gifs.open")} title={t("common.gifs.open")} aria-expanded={gifOpen}>
          GIF
        </button>
      )}
      {gifOpen && gifs && (
        <GifPicker
          className="composer-picker"
          provider={gifs.provider}
          onClose={() => setGifOpen(false)}
          onPick={(g) => {
            setGifOpen(false);
            sendGif(g);
          }}
        />
      )}
      <button className="emoji-button sticker-button" onClick={() => setStickerOpen(!stickerOpen)} aria-label={t("common.stickers.title")} title={t("common.stickers.title")} aria-expanded={stickerOpen}>
        <StickerIcon />
      </button>
      {stickerOpen && (
        <StickerPicker
          server={server}
          onClose={() => setStickerOpen(false)}
          onPick={(st) => {
            setStickerOpen(false);
            sendSticker(st.id);
          }}
        />
      )}
      <button className="emoji-button" onClick={() => setEmojiOpen(!emojiOpen)} aria-label={t("common.emoji.title")} title={t("common.emoji.title")} aria-expanded={emojiOpen}>
        <Smile />
      </button>
      {emojiOpen && (
        <EmojiPicker
          className="composer-picker"
          onClose={() => setEmojiOpen(false)}
          onPick={(picked) => {
            const e = fromTokens(picked, state, server);
            const pos = ref.current?.selectionStart ?? text.length;
            const next = text.slice(0, pos) + e + text.slice(pos);
            setText(next);
            setEmojiOpen(false);
            requestAnimationFrame(() => {
              ref.current?.focus();
              ref.current?.setSelectionRange(pos + e.length, pos + e.length);
            });
          }}
        />
      )}
      {!text.trim() && !files.length && canRecord && (
        <VoiceRecordButton channel={channel} onError={setError} onRecording={setRecording} />
      )}
      </div>
    </div>
  );
}
