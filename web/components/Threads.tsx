"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, ApiError, getToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import {
  ChannelType,
  displayName,
  has,
  Perm,
  type Attachment,
  type Channel,
  type ForumTag,
  type Message,
  type Server,
  type ThreadListing,
} from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { ChatView } from "./ChatView";
import { formatSize } from "./MessageExtras";
import { Modal } from "./Modal";
import { MembersToggle, NavButton } from "./HeaderControls";
import { Archive, Lock, LockKeyhole, MessageCircle, MessagesSquare, Paperclip, Settings, X } from "lucide-react";
import { Image as ImageIcon, MessageSquareText as ThreadIcon } from "lucide-react";

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

function ago(iso: string) {
  const s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
  if (s < 60) return "now";
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  if (s < 86400) return `${Math.floor(s / 3600)}h`;
  return `${Math.floor(s / 86400)}d`;
}

/** A thread from the server's active list, or fetched (archived threads aren't in the list). */
export function useThread(server: Server, threadId: string | undefined) {
  const fromState = server.threads?.find((t) => t.id === threadId);
  const [fetched, setFetched] = useState<Channel | null>(null);
  const [missing, setMissing] = useState(false);
  useEffect(() => {
    setFetched(null);
    setMissing(false);
    if (!threadId || fromState) return;
    api<Channel>("GET", `/channels/${threadId}`)
      .then(setFetched)
      .catch(() => setMissing(true));
  }, [threadId, fromState]);
  return { thread: fromState ?? fetched, missing };
}

export function TagChips({ tags, ids }: { tags: ForumTag[] | undefined; ids: string[] }) {
  const list = (tags ?? []).filter((t) => ids.includes(t.id));
  if (!list.length) return null;
  return (
    <span className="tag-chips">
      {list.map((t) => (
        <span key={t.id} className="tag-chip">
          {t.emoji ? `${t.emoji} ` : ""}
          {t.name}
        </span>
      ))}
    </span>
  );
}

/** The side panel that shows one thread or post. */
export function ThreadPanel({ server, threadId, onClose }: { server: Server; threadId: string; onClose: () => void }) {
  const { state } = useApp();
  const { t } = useT();
  const { thread, missing } = useThread(server, threadId);
  const [menu, setMenu] = useState(false);
  const [error, setError] = useState("");
  if (missing) {
    return (
      <aside className="thread-panel">
        <header className="thread-header">
          <span className="muted">{t("common.threads.gone")}</span>
          <button className="icon-button" onClick={onClose} aria-label={t("common.threads.close")}>
            <X />
          </button>
        </header>
      </aside>
    );
  }
  if (!thread) return <aside className="thread-panel" aria-busy="true" />;
  const meta = thread.thread_metadata;
  const parent = server.channels.find((c) => c.id === thread.parent_id);
  const manager = has(server.permissions, Perm.MANAGE_THREADS);
  const owner = thread.owner_id === state.me?.id;
  const joined = (server.joined_threads ?? []).includes(thread.id);
  const patch = (body: Record<string, unknown>) =>
    api("PATCH", `/channels/${thread.id}`, body).catch((e) => setError(errText(e)));

  return (
    <aside className="thread-panel" aria-label={thread.name ?? ""}>
      <header className="thread-header">
        <div className="thread-title">
          {thread.type === ChannelType.THREAD_PRIVATE ? <Lock aria-hidden="true" /> : <ThreadIcon aria-hidden="true" />}
          <h2 className="truncate">{thread.name}</h2>
          {meta?.archived && <span className="muted small">{t("common.threads.archived")}</span>}
          {meta?.locked && <span title={t("common.threads.locked")}><LockKeyhole /></span>}
        </div>
        <div className="row">
          <button className="icon-button" onClick={() => setMenu(!menu)} aria-haspopup="menu" aria-expanded={menu} aria-label={t("common.threads.options")}>
            ⋯
          </button>
          <button className="icon-button" onClick={onClose} aria-label={t("common.threads.close")} title={t("common.threads.close")}>
            <X />
          </button>
        </div>
        {menu && (
          <ul className="menu thread-menu" role="menu" onClick={() => setMenu(false)}>
            <li role="none">
              <button
                role="menuitem"
                onClick={() => api(joined ? "DELETE" : "PUT", `/channels/${thread.id}/thread-members/@me`).catch((e) => setError(errText(e)))}
              >
                {t(joined ? "common.threads.leave" : "common.threads.join")}
              </button>
            </li>
            {(owner || manager) && (
              <li role="none">
                <button role="menuitem" onClick={() => patch({ archived: !meta?.archived })}>
                  {t(meta?.archived ? "common.threads.unarchive" : "common.threads.archive")}
                </button>
              </li>
            )}
            {manager && (
              <li role="none">
                <button role="menuitem" onClick={() => patch({ locked: !meta?.locked })}>
                  {t(meta?.locked ? "common.threads.unlock" : "common.threads.lock")}
                </button>
              </li>
            )}
            {manager && (
              <li role="none">
                <button
                  role="menuitem"
                  className="danger"
                  onClick={() => {
                    if (confirm(t("common.threads.delete_confirm"))) {
                      api("DELETE", `/channels/${thread.id}`).then(onClose).catch((e) => setError(errText(e)));
                    }
                  }}
                >
                  {t("common.threads.delete")}
                </button>
              </li>
            )}
          </ul>
        )}
      </header>
      {parent && (parent.available_tags?.length ?? 0) > 0 && (
        <div className="thread-tags">
          <TagChips tags={parent.available_tags} ids={meta?.applied_tags ?? []} />
        </div>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      <ChatView channel={thread} embedded />
    </aside>
  );
}

/** Ask for a name and start a thread, either from a message or on its own. */
export function CreateThreadModal({
  channel,
  message,
  onClose,
  onCreated,
}: {
  channel: Channel;
  message?: Message;
  onClose: () => void;
  onCreated: (thread: Channel) => void;
}) {
  const { t } = useT();
  const server = useApp().state.servers[channel.server_id ?? ""];
  const [name, setName] = useState(message ? message.content.slice(0, 60).trim() || t("common.threads.default_name") : "");
  const [priv, setPriv] = useState(false);
  const [error, setError] = useState("");
  const canPrivate = !message && channel.type === ChannelType.TEXT && has(server?.permissions, Perm.CREATE_PRIVATE_THREADS);
  return (
    <Modal title={t("common.threads.create")} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            const th = await api<Channel>("POST", `/channels/${channel.id}/threads`, {
              name,
              type: priv ? ChannelType.THREAD_PRIVATE : ChannelType.THREAD_PUBLIC,
              message_id: message?.id,
            });
            onCreated(th);
          } catch (err) {
            setError(errText(err));
          }
        }}
      >
        <label>
          {t("common.threads.name")}
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required autoFocus />
        </label>
        {canPrivate && (
          <label className="check">
            <input type="checkbox" checked={priv} onChange={(e) => setPriv(e.target.checked)} />
            {t("common.threads.private")}
          </label>
        )}
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit">
          {t("common.threads.create")}
        </button>
      </form>
    </Modal>
  );
}

/** The threads button in a channel header: active threads, archived threads, and "new thread". */
export function ThreadsButton({ server, channel }: { server: Server; channel: Channel }) {
  const { setView, view } = useApp();
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const [creating, setCreating] = useState(false);
  const [archived, setArchived] = useState<ThreadListing[] | null>(null);
  const active = (server.threads ?? []).filter((x) => x.parent_id === channel.id && !x.thread_metadata?.archived);
  const openThread = (id: string) => {
    setOpen(false);
    setView({ kind: "server", serverId: server.id, channelId: channel.id, threadId: id });
  };
  const canCreate = has(server.permissions, Perm.CREATE_PUBLIC_THREADS) || has(server.permissions, Perm.CREATE_PRIVATE_THREADS);
  void view;
  return (
    <div className="threads-button">
      <button className="icon-button" onClick={() => setOpen(!open)} aria-expanded={open} title={t("common.threads.title")} aria-label={t("common.threads.title")}>
        <ThreadIcon />
      </button>
      {open && (
        <div className="popover" role="dialog" aria-label={t("common.threads.title")}>
          <div className="row">
            <strong className="grow">{t("common.threads.title")}</strong>
            {canCreate && (
              <button className="primary" onClick={() => setCreating(true)}>
                {t("common.threads.create")}
              </button>
            )}
          </div>
          <ul className="thread-list">
            {active.map((th) => (
              <li key={th.id}>
                <button className="link-row" onClick={() => openThread(th.id)}>
                  {th.type === ChannelType.THREAD_PRIVATE ? <Lock /> : <ThreadIcon />}
                  <span className="truncate grow">{th.name}</span>
                  <span className="muted small">{t("common.threads.count", { count: th.thread_metadata?.message_count ?? 0 })}</span>
                </button>
              </li>
            ))}
            {active.length === 0 && <li className="muted small">{t("common.threads.none")}</li>}
          </ul>
          {archived === null ? (
            <button
              className="link"
              onClick={() =>
                api<{ threads: ThreadListing[] }>("GET", `/channels/${channel.id}/threads?archived=true&limit=25`)
                  .then((r) => setArchived(r.threads))
                  .catch(() => setArchived([]))
              }
            >
              {t("common.threads.show_archived")}
            </button>
          ) : (
            <>
              <strong className="small">{t("common.threads.archived")}</strong>
              <ul className="thread-list">
                {archived.map((th) => (
                  <li key={th.id}>
                    <button className="link-row" onClick={() => openThread(th.id)}>
                      <Archive />
                      <span className="truncate grow">{th.name}</span>
                    </button>
                  </li>
                ))}
                {archived.length === 0 && <li className="muted small">{t("common.threads.none")}</li>}
              </ul>
            </>
          )}
        </div>
      )}
      {creating && (
        <CreateThreadModal
          channel={channel}
          onClose={() => setCreating(false)}
          onCreated={(th) => {
            setCreating(false);
            openThread(th.id);
          }}
        />
      )}
    </div>
  );
}

// ---------- Forum and media channels ----------

export function ForumView({ server, channel }: { server: Server; channel: Channel }) {
  const { setView, view } = useApp();
  const { t } = useT();
  const media = channel.type === ChannelType.MEDIA;
  const [posts, setPosts] = useState<ThreadListing[] | null>(null);
  const [more, setMore] = useState(false);
  const [tag, setTag] = useState<string>("");
  const [sort, setSort] = useState(channel.default_sort === 1 ? "created" : "activity");
  const [archived, setArchived] = useState(false);
  const [composing, setComposing] = useState(false);
  const [editingTags, setEditingTags] = useState(false);
  const [error, setError] = useState("");
  const canManage = has(server.permissions, Perm.MANAGE_CHANNELS);
  const canPost = has(server.permissions, Perm.SEND_MESSAGES);
  // Refetch when a post in this channel is created, changed, or gets a message.
  const changeKey = (server.threads ?? [])
    .filter((x) => x.parent_id === channel.id)
    .map((x) => `${x.id}:${x.thread_metadata?.message_count}:${x.thread_metadata?.archived}:${x.name}:${x.thread_metadata?.applied_tags.join(".")}`)
    .join("|");

  const load = useCallback(
    (before?: string) => {
      const q = new URLSearchParams({ limit: "25", sort, archived: String(archived) });
      if (tag) q.set("tag", tag);
      if (before) q.set("before", before);
      api<{ threads: ThreadListing[]; has_more: boolean }>("GET", `/channels/${channel.id}/threads?${q}`)
        .then((r) => {
          setMore(r.has_more);
          setPosts((cur) => (before && cur ? [...cur, ...r.threads] : r.threads));
        })
        .catch((e) => setError(errText(e)));
    },
    [channel.id, sort, tag, archived],
  );
  useEffect(() => load(), [load, changeKey]);

  const openPost = (id: string) => setView({ kind: "server", serverId: server.id, channelId: channel.id, threadId: id });
  const selected = view.kind === "server" ? view.threadId : undefined;

  return (
    <section className="chat forum" aria-label={channel.name ?? ""}>
      <header className="chat-header">
        <NavButton />
        <h1>
          <span aria-hidden="true" className="muted">
            {media ? <ImageIcon /> : <MessagesSquare />}
          </span>{" "}
          {channel.name}
        </h1>
        {canManage && (
          <button className="icon-button push-right" onClick={() => setEditingTags(true)} title={t("common.forum.settings")} aria-label={t("common.forum.settings")}>
            <Settings />
          </button>
        )}
        <MembersToggle />
      </header>
      <div className="forum-body">
        {channel.topic && (
          <details className="forum-guidelines" open>
            <summary>{t("common.forum.guidelines")}</summary>
            <p>{channel.topic}</p>
          </details>
        )}
        <div className="forum-toolbar">
          {canPost && (
            <button className="primary" onClick={() => setComposing(true)}>
              {t(media ? "common.forum.new_media" : "common.forum.new_post")}
            </button>
          )}
          <select value={sort} onChange={(e) => setSort(e.target.value)} aria-label={t("common.forum.sort")}>
            <option value="activity">{t("common.forum.sort_activity")}</option>
            <option value="created">{t("common.forum.sort_created")}</option>
          </select>
          <label className="check small">
            <input type="checkbox" checked={archived} onChange={(e) => setArchived(e.target.checked)} />
            {t("common.forum.show_archived")}
          </label>
        </div>
        {(channel.available_tags?.length ?? 0) > 0 && (
          <div className="tag-filter" role="group" aria-label={t("common.forum.filter")}>
            {channel.available_tags!.map((tg) => (
              <button key={tg.id} className={`tag-chip ${tag === tg.id ? "on" : ""}`} aria-pressed={tag === tg.id} onClick={() => setTag(tag === tg.id ? "" : tg.id)}>
                {tg.emoji ? `${tg.emoji} ` : ""}
                {tg.name}
              </button>
            ))}
          </div>
        )}
        {error && <p className="error">{error}</p>}
        <ul className={media ? "media-grid" : "post-list"}>
          {posts?.map((p) => (
            <li key={p.id} className={selected === p.id ? "active" : ""}>
              <button className="post-card" onClick={() => openPost(p.id)}>
                {media ? <MediaThumb post={p} /> : null}
                <span className="post-title">{p.name}</span>
                <TagChips tags={channel.available_tags} ids={p.thread_metadata?.applied_tags ?? []} />
                {!media && p.first_message?.content && <span className="post-snippet muted">{p.first_message.content.slice(0, 200)}</span>}
                <span className="post-meta muted small">
                  <Avatar user={p.owner ?? undefined} size={18} /> {displayName(p.owner)} · <MessageCircle /> {Math.max(0, (p.thread_metadata?.message_count ?? 1) - 1)} ·{" "}
                  {ago(p.thread_metadata?.last_activity_at ?? p.thread_metadata?.created_at ?? new Date().toISOString())}
                  {p.thread_metadata?.locked && <> · <LockKeyhole /></>}
                </span>
              </button>
            </li>
          ))}
          {posts?.length === 0 && <li className="muted empty">{t(media ? "common.forum.empty_media" : "common.forum.empty")}</li>}
        </ul>
        {more && posts && (
          <button className="link" onClick={() => load(posts[posts.length - 1].id)}>
            {t("common.chat.load_more")}
          </button>
        )}
      </div>
      {composing && (
        <NewPostModal
          channel={channel}
          onClose={() => setComposing(false)}
          onCreated={(id) => {
            setComposing(false);
            load();
            openPost(id);
          }}
        />
      )}
      {editingTags && <ForumSettingsModal channel={channel} onClose={() => setEditingTags(false)} />}
    </section>
  );
}

function MediaThumb({ post }: { post: ThreadListing }) {
  const img = post.first_message?.attachments.find((a) => a.content_type.startsWith("image/"));
  const vid = post.first_message?.attachments.find((a) => a.content_type.startsWith("video/"));
  if (img) return <img className="media-thumb" src={img.url} alt={img.description ?? post.name ?? ""} loading="lazy" />;
  if (vid) return <video className="media-thumb" src={vid.url} muted preload="metadata" />;
  return <span className="media-thumb placeholder"><ImageIcon /></span>;
}

interface Upload {
  key: string;
  name: string;
  size: number;
  attachment?: Attachment;
  error?: string;
}

function NewPostModal({ channel, onClose, onCreated }: { channel: Channel; onClose: () => void; onCreated: (id: string) => void }) {
  const { t } = useT();
  const server = useApp().state.servers[channel.server_id ?? ""];
  const media = channel.type === ChannelType.MEDIA;
  const [title, setTitle] = useState("");
  const [content, setContent] = useState("");
  const [tags, setTags] = useState<string[]>([]);
  const [files, setFiles] = useState<Upload[]>([]);
  const [error, setError] = useState("");
  const fileInput = useRef<HTMLInputElement>(null);
  const manager = has(server?.permissions, Perm.MANAGE_THREADS);

  const addFiles = (list: File[]) => {
    for (const f of list) {
      const key = `${f.name}-${Math.random()}`;
      setFiles((cur) => [...cur, { key, name: f.name, size: f.size }]);
      const form = new FormData();
      form.append("file", f);
      fetch(`/api/v1/channels/${channel.id}/attachments`, { method: "POST", headers: { authorization: `Bearer ${getToken()}` }, body: form })
        .then(async (r) => {
          const j = await r.json();
          if (!r.ok) throw new Error(j.message ?? "Upload failed");
          setFiles((cur) => cur.map((x) => (x.key === key ? { ...x, attachment: j } : x)));
        })
        .catch((e) => setFiles((cur) => cur.map((x) => (x.key === key ? { ...x, error: String(e.message ?? e) } : x))));
    }
  };
  const busy = files.some((f) => !f.attachment && !f.error);
  return (
    <Modal title={t(media ? "common.forum.new_media" : "common.forum.new_post")} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          setError("");
          try {
            const th = await api<Channel>("POST", `/channels/${channel.id}/threads`, {
              name: title,
              message: { content, attachment_ids: files.filter((f) => f.attachment).map((f) => f.attachment!.id) },
              applied_tags: tags,
            });
            onCreated(th.id);
          } catch (err) {
            setError(errText(err));
          }
        }}
      >
        <label>
          {t("common.forum.title")}
          <input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={100} required autoFocus />
        </label>
        <label>
          {t("common.forum.message")}
          <textarea value={content} onChange={(e) => setContent(e.target.value)} rows={5} maxLength={2000} required={!media} />
        </label>
        <div className="row wrap">
          <button type="button" onClick={() => fileInput.current?.click()}>
            <Paperclip /> {t(media ? "common.forum.add_media" : "common.chat.attach")}
          </button>
          <input
            ref={fileInput}
            type="file"
            multiple
            hidden
            accept={media ? "image/*,video/*" : undefined}
            onChange={(e) => {
              addFiles(Array.from(e.target.files ?? []));
              e.target.value = "";
            }}
          />
          {files.map((f) => (
            <span key={f.key} className={`file-chip ${f.error ? "error" : ""}`}>
              {f.error ? `${f.name}: ${f.error}` : `${f.name} (${formatSize(f.size)})${f.attachment ? "" : " …"}`}
              <button type="button" className="icon-button" onClick={() => setFiles((cur) => cur.filter((x) => x.key !== f.key))} aria-label={t("common.chat.remove_file", { name: f.name })}>
                <X />
              </button>
            </span>
          ))}
        </div>
        {(channel.available_tags?.length ?? 0) > 0 && (
          <fieldset className="tag-filter">
            <legend>{t("common.forum.tags")}</legend>
            {channel.available_tags!.filter((tg) => manager || !tg.moderated).map((tg) => (
              <button
                type="button"
                key={tg.id}
                className={`tag-chip ${tags.includes(tg.id) ? "on" : ""}`}
                aria-pressed={tags.includes(tg.id)}
                onClick={() => setTags(tags.includes(tg.id) ? tags.filter((x) => x !== tg.id) : [...tags, tg.id].slice(0, 5))}
              >
                {tg.emoji ? `${tg.emoji} ` : ""}
                {tg.name}
              </button>
            ))}
          </fieldset>
        )}
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit" disabled={busy || (media && !files.some((f) => f.attachment))}>
          {t("common.forum.post")}
        </button>
      </form>
    </Modal>
  );
}

function ForumSettingsModal({ channel, onClose }: { channel: Channel; onClose: () => void }) {
  const { t } = useT();
  const [topic, setTopic] = useState(channel.topic ?? "");
  const [tags, setTags] = useState<ForumTag[]>(channel.available_tags ?? []);
  const [sort, setSort] = useState(channel.default_sort ?? 0);
  const [newTag, setNewTag] = useState("");
  const [newEmoji, setNewEmoji] = useState("");
  const [error, setError] = useState("");
  const canAdd = newTag.trim().length > 0 && tags.length < 20;
  return (
    <Modal title={t("common.forum.settings")} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            await api("PATCH", `/channels/${channel.id}`, { topic, available_tags: tags, default_sort: sort });
            onClose();
          } catch (err) {
            setError(errText(err));
          }
        }}
      >
        <label>
          {t("common.forum.guidelines")}
          <textarea value={topic} onChange={(e) => setTopic(e.target.value)} rows={3} maxLength={1024} />
        </label>
        <label>
          {t("common.forum.default_sort")}
          <select value={sort} onChange={(e) => setSort(Number(e.target.value))}>
            <option value={0}>{t("common.forum.sort_activity")}</option>
            <option value={1}>{t("common.forum.sort_created")}</option>
          </select>
        </label>
        <fieldset className="stack">
          <legend>{t("common.forum.tags")}</legend>
          <ul className="tag-editor">
            {tags.map((tg, i) => (
              <li key={tg.id || i}>
                <span>
                  {tg.emoji ? `${tg.emoji} ` : ""}
                  {tg.name}
                </span>
                <label className="check small">
                  <input
                    type="checkbox"
                    checked={tg.moderated}
                    onChange={(e) => setTags(tags.map((x, j) => (j === i ? { ...x, moderated: e.target.checked } : x)))}
                  />
                  {t("common.forum.mods_only")}
                </label>
                <button type="button" className="icon-button" onClick={() => setTags(tags.filter((_, j) => j !== i))} aria-label={t("common.actions.delete")}>
                  <X />
                </button>
              </li>
            ))}
          </ul>
          <div className="row">
            <input className="emoji-input" value={newEmoji} onChange={(e) => setNewEmoji(e.target.value)} placeholder=":)" maxLength={8} aria-label={t("common.forum.tag_emoji")} />
            <input value={newTag} onChange={(e) => setNewTag(e.target.value)} placeholder={t("common.forum.tag_name")} maxLength={20} aria-label={t("common.forum.tag_name")} />
            <button
              type="button"
              disabled={!canAdd}
              onClick={() => {
                setTags([...tags, { id: "", name: newTag.trim(), emoji: newEmoji.trim() || null, moderated: false }]);
                setNewTag("");
                setNewEmoji("");
              }}
            >
              {t("common.forum.add_tag")}
            </button>
          </div>
        </fieldset>
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit">
          {t("common.actions.save")}
        </button>
      </form>
    </Modal>
  );
}

/** Joined, active threads under a channel in the sidebar. */
export function SidebarThreads({ server, channel }: { server: Server; channel: Channel }) {
  const { view, setView } = useApp();
  const joined = useMemo(() => new Set(server.joined_threads ?? []), [server.joined_threads]);
  const list = (server.threads ?? []).filter((x) => x.parent_id === channel.id && !x.thread_metadata?.archived && joined.has(x.id));
  if (!list.length || channel.type === ChannelType.FORUM || channel.type === ChannelType.MEDIA) return null;
  return (
    <ul className="sidebar-threads">
      {list.slice(0, 8).map((th) => {
        const active = view.kind === "server" && view.threadId === th.id;
        return (
          <li key={th.id}>
            <button
              className={`channel thread ${active ? "active" : ""}`}
              onClick={() => setView({ kind: "server", serverId: server.id, channelId: channel.id, threadId: th.id })}
              aria-current={active ? "page" : undefined}
            >
              <span className="truncate">{th.name}</span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}
