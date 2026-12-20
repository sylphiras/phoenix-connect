"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { useVoice } from "@/lib/voice";
import { displayName, type Attachment, type Channel, type Nest, type NestBoardItem } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { ChatView } from "./ChatView";
import { MembersToggle, NavButton } from "./HeaderControls";
import { Markdown } from "./Markdown";
import { Attachments } from "./MessageExtras";
import { Modal } from "./Modal";
import { VoiceView } from "./Voice";
import { Bird, Calendar, Check, ClipboardList, Crown, FileText, Image as ImageIcon, Link as LinkIcon, MessageSquare, PhoneOff, Pin, Plus, Settings, StickyNote, Trash2, UserPlus, Volume2, X } from "lucide-react";

/** Tile colors for Nests (index stored on the Nest). */
export const NEST_COLORS = ["#ff7a1a", "#e0456b", "#8b5cf6", "#3b82f6", "#14b8a6", "#22c55e", "#eab308", "#64748b"];

type Tab = "chat" | "board" | "notes" | "media";

export function NestIcon({ nest, size = 28 }: { nest: Pick<Nest, "name" | "icon_url" | "color">; size?: number }) {
  if (nest.icon_url) {
    // eslint-disable-next-line @next/next/no-img-element
    return <img className="nest-icon" src={nest.icon_url} alt="" width={size} height={size} />;
  }
  return (
    <span className="nest-icon" aria-hidden="true" style={{ width: size, height: size, background: NEST_COLORS[nest.color] ?? NEST_COLORS[0], fontSize: size * 0.45 }}>
      {nest.name.slice(0, 1).toUpperCase()}
    </span>
  );
}

function errText(e: unknown) {
  return e instanceof ApiError ? e.message : String((e as Error)?.message ?? e);
}

async function uploadToChannel(channelId: string, file: File): Promise<Attachment> {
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

function voiceChannelOf(nest: Nest): Channel {
  return {
    id: nest.voice_channel_id,
    server_id: null,
    type: 9,
    name: nest.name,
    topic: null,
    parent_id: null,
    position: 0,
    slowmode_seconds: 0,
    owner_id: nest.owner_id,
    last_message_id: null,
    nest_id: nest.id,
  };
}

export function NestView({ nest, tab }: { nest: Nest; tab: Tab }) {
  const { t } = useT();
  const { state, setView } = useApp();
  const voice = useVoice();
  const [settings, setSettings] = useState(false);
  const inVoice = voice.channelId === nest.voice_channel_id;
  const voiceChannel = useMemo(() => voiceChannelOf(nest), [nest]);
  const inRoom = Object.values(state.voice).filter((v) => v.channel_id === nest.voice_channel_id);
  const canManage = nest.owner_id === state.me?.id;
  const tabs: { id: Tab; icon: React.ReactNode; label: string }[] = [
    { id: "chat", icon: <MessageSquare />, label: t("nests.tabs.chat") },
    { id: "board", icon: <ClipboardList />, label: t("nests.tabs.board") },
    { id: "notes", icon: <StickyNote />, label: t("nests.tabs.notes") },
    { id: "media", icon: <ImageIcon />, label: t("nests.tabs.media") },
  ];
  return (
    <section className="chat nest-view" aria-label={nest.name}>
      <header className="chat-header">
        <NavButton />
        <NestIcon nest={nest} size={24} />
        <h1 className="truncate">{nest.name}</h1>
        <nav className="nest-tabs" role="tablist" aria-label={t("nests.sections")}>
          {tabs.map((x) => (
            <button
              key={x.id}
              role="tab"
              aria-selected={tab === x.id}
              className={tab === x.id ? "on" : ""}
              onClick={() => setView({ kind: "nest", nestId: nest.id, tab: x.id })}
            >
              {x.icon} <span className="nest-tab-label">{x.label}</span>
            </button>
          ))}
        </nav>
        {state.voiceEnabled && !inVoice && (
          <button className="primary nest-join" onClick={() => voice.join(nest.voice_channel_id)} disabled={voice.connecting} title={t("nests.join_voice")}>
            <Volume2 aria-hidden="true" /> {inRoom.length ? t("nests.join_voice_count", { count: inRoom.length }) : t("nests.join_voice")}
          </button>
        )}
        {inVoice && (
          <button className="danger-bg nest-join" onClick={() => voice.leave()} title={t("nests.leave_voice")}>
            <PhoneOff aria-hidden="true" /> {t("nests.leave_voice")}
          </button>
        )}
        <button className="icon-button" onClick={() => setSettings(true)} title={t("nests.settings")} aria-label={t("nests.settings")}>
          <Settings />
        </button>
        <MembersToggle />
      </header>
      {inVoice && (
        <div className="call-stage">
          <VoiceView channel={voiceChannel} title={nest.name} />
        </div>
      )}
      {nest.description && tab === "chat" && <p className="nest-description muted small">{nest.description}</p>}
      {tab === "chat" && <ChatView channel={nest.chat_channel} embedded />}
      {tab === "board" && <NestBoard nest={nest} />}
      {tab === "notes" && <NestNotes nest={nest} />}
      {tab === "media" && <NestMedia nest={nest} />}
      {settings && <NestSettings nest={nest} canManage={canManage} onClose={() => setSettings(false)} />}
    </section>
  );
}

/* ---------- Board ---------- */

function NestBoard({ nest }: { nest: Nest }) {
  const { t } = useT();
  const { state } = useApp();
  const [items, setItems] = useState<NestBoardItem[] | null>(null);
  const [error, setError] = useState("");
  const [adding, setAdding] = useState<"link" | "file" | "plan" | null>(null);
  useEffect(() => {
    api<NestBoardItem[]>("GET", `/nests/${nest.id}/board`).then(setItems).catch((e) => setError(errText(e)));
    const on = (e: Event) => {
      const ev = (e as CustomEvent<{ t: string; d: any }>).detail;
      if (ev.t !== "NEST_BOARD_UPDATE" || ev.d.nest_id !== nest.id) return;
      setItems((cur) => {
        if (!cur) return cur;
        if (ev.d.deleted_id) return cur.filter((x) => x.id !== ev.d.deleted_id);
        const it = ev.d.item as NestBoardItem;
        return cur.some((x) => x.id === it.id) ? cur.map((x) => (x.id === it.id ? it : x)) : [it, ...cur];
      });
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [nest.id]);
  const patch = (it: NestBoardItem, body: Partial<NestBoardItem>) => api("PATCH", `/nests/${nest.id}/board/${it.id}`, body).catch((e) => setError(errText(e)));
  const remove = (it: NestBoardItem) => api("DELETE", `/nests/${nest.id}/board/${it.id}`).catch((e) => setError(errText(e)));
  const author = (id: string) => nest.members.find((m) => m.id === id);
  const sorted = (list: NestBoardItem[]) => [...list].sort((a, b) => Number(b.pinned) - Number(a.pinned) || Number(a.done) - Number(b.done) || (a.due_at ?? "9").localeCompare(b.due_at ?? "9") || (a.id < b.id ? 1 : -1));
  const groups: { kind: NestBoardItem["kind"]; title: string; icon: React.ReactNode }[] = [
    { kind: "plan", title: t("nests.board.plans"), icon: <Calendar /> },
    { kind: "link", title: t("nests.board.links"), icon: <LinkIcon /> },
    { kind: "file", title: t("nests.board.files"), icon: <FileText /> },
  ];
  return (
    <div className="nest-pane">
      <div className="row nest-pane-actions">
        <button onClick={() => setAdding("plan")}><Calendar aria-hidden="true" /> {t("nests.board.add_plan")}</button>
        <button onClick={() => setAdding("link")}><LinkIcon aria-hidden="true" /> {t("nests.board.add_link")}</button>
        <button onClick={() => setAdding("file")}><FileText aria-hidden="true" /> {t("nests.board.add_file")}</button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {!items && !error && <p className="muted">…</p>}
      {items && items.length === 0 && <p className="muted nest-empty">{t("nests.board.empty")}</p>}
      {items &&
        groups.map((g) => {
          const list = sorted(items.filter((x) => x.kind === g.kind));
          if (!list.length) return null;
          return (
            <section key={g.kind} className="nest-board-group">
              <h3 className="category">{g.icon} {g.title}</h3>
              <ul className="nest-board-list">
                {list.map((it) => (
                  <li key={it.id} className={`nest-board-item ${it.done ? "done" : ""}`}>
                    {it.kind === "plan" && (
                      <input type="checkbox" checked={it.done} onChange={(e) => patch(it, { done: e.target.checked })} aria-label={t("nests.board.done")} />
                    )}
                    <div className="grow stack-tight">
                      {it.kind === "link" && it.url ? (
                        <a href={it.url} target="_blank" rel="noopener noreferrer" className="truncate"><strong>{it.title}</strong></a>
                      ) : (
                        <strong className="nest-item-title">{it.title}</strong>
                      )}
                      {it.body && <div className="small"><Markdown text={it.body} /></div>}
                      {it.file && <Attachments items={[it.file]} />}
                      <span className="muted small">
                        {it.due_at && <><Calendar className="inline-icon" aria-hidden="true" /> {new Date(it.due_at).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })} · </>}
                        {t("nests.board.added_by", { name: displayName(author(it.author_id)) || "?" })}
                      </span>
                    </div>
                    <button className={`icon-button ${it.pinned ? "on" : ""}`} onClick={() => patch(it, { pinned: !it.pinned })} title={t(it.pinned ? "nests.board.unpin" : "nests.board.pin")} aria-label={t(it.pinned ? "nests.board.unpin" : "nests.board.pin")} aria-pressed={it.pinned}>
                      <Pin />
                    </button>
                    {(it.author_id === state.me?.id || nest.owner_id === state.me?.id) && (
                      <button className="icon-button" onClick={() => remove(it)} title={t("nests.board.remove")} aria-label={t("nests.board.remove")}>
                        <Trash2 />
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      {adding && <AddBoardItem nest={nest} kind={adding} onClose={() => setAdding(null)} />}
    </div>
  );
}

function AddBoardItem({ nest, kind, onClose }: { nest: Nest; kind: "link" | "file" | "plan"; onClose: () => void }) {
  const { t } = useT();
  const [title, setTitle] = useState("");
  const [url, setUrl] = useState("");
  const [body, setBody] = useState("");
  const [due, setDue] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      let attachment_id: string | undefined;
      if (kind === "file") {
        if (!file) throw new Error(t("nests.board.pick_file"));
        attachment_id = (await uploadToChannel(nest.chat_channel_id, file)).id;
      }
      await api("POST", `/nests/${nest.id}/board`, {
        kind,
        title: title || undefined,
        url: kind === "link" ? url : undefined,
        body: body || undefined,
        attachment_id,
        due_at: kind === "plan" && due ? new Date(due).toISOString() : undefined,
      });
      onClose();
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal title={t(`nests.board.add_${kind}`)} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        {kind === "link" && (
          <label>
            {t("nests.board.url")}
            <input type="url" required value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://" autoFocus />
          </label>
        )}
        {kind === "file" && (
          <label>
            {t("nests.board.file")}
            <input type="file" required onChange={(e) => setFile(e.target.files?.[0] ?? null)} />
          </label>
        )}
        <label>
          {t("nests.board.title")}
          <input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} required={kind === "plan"} autoFocus={kind === "plan"} />
        </label>
        {kind === "plan" && (
          <label>
            {t("nests.board.when")}
            <input type="datetime-local" value={due} onChange={(e) => setDue(e.target.value)} />
          </label>
        )}
        <label>
          {t("nests.board.details")}
          <textarea value={body} onChange={(e) => setBody(e.target.value)} maxLength={2000} rows={3} />
        </label>
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit" disabled={busy}>{t("nests.board.add")}</button>
      </form>
    </Modal>
  );
}

/* ---------- Notes ---------- */

interface Notes {
  content: string;
  version: number;
  updated_by: string | null;
  updated_at: string | null;
}

function NestNotes({ nest }: { nest: Nest }) {
  const { t } = useT();
  const [notes, setNotes] = useState<Notes | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const draftRef = useRef(draft);
  draftRef.current = draft;
  useEffect(() => {
    api<Notes>("GET", `/nests/${nest.id}/notes`).then(setNotes).catch((e) => setError(errText(e)));
    const on = (e: Event) => {
      const ev = (e as CustomEvent<{ t: string; d: any }>).detail;
      if (ev.t === "NEST_NOTES_UPDATE" && ev.d.nest_id === nest.id) setNotes(ev.d);
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [nest.id]);
  const save = async () => {
    if (!notes || draft === null) return;
    setSaving(true);
    setError("");
    try {
      setNotes(await api<Notes>("PUT", `/nests/${nest.id}/notes`, { content: draft, version: notes.version }));
      setDraft(null);
    } catch (e) {
      setError(errText(e));
    } finally {
      setSaving(false);
    }
  };
  const editor = nest.members.find((m) => m.id === notes?.updated_by);
  return (
    <div className="nest-pane nest-notes">
      {!notes && !error && <p className="muted">…</p>}
      {notes && draft === null && (
        <>
          <div className="row nest-pane-actions">
            <button className="primary" onClick={() => setDraft(notes.content)}>{t("nests.notes.edit")}</button>
            {notes.updated_at && (
              <span className="muted small">{t("nests.notes.last_edit", { name: displayName(editor) || "?", when: new Date(notes.updated_at).toLocaleString() })}</span>
            )}
          </div>
          {notes.content ? <div className="nest-notes-body"><Markdown text={notes.content} /></div> : <p className="muted nest-empty">{t("nests.notes.empty")}</p>}
        </>
      )}
      {notes && draft !== null && (
        <>
          <textarea className="nest-notes-editor" value={draft} onChange={(e) => setDraft(e.target.value)} maxLength={50_000} autoFocus aria-label={t("nests.tabs.notes")} />
          {notes.version > 0 && notes.content !== draft && <p className="muted small">{t("nests.notes.hint")}</p>}
          <div className="row">
            <button onClick={() => setDraft(null)}>{t("common.chat.cancel")}</button>
            <button className="primary" onClick={save} disabled={saving}>{t("common.chat.save")}</button>
          </div>
        </>
      )}
      {error && <p className="error" role="alert">{error}</p>}
    </div>
  );
}

/* ---------- Media ---------- */

function NestMedia({ nest }: { nest: Nest }) {
  const { t } = useT();
  const [items, setItems] = useState<{ attachment: Attachment }[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    api<{ attachment: Attachment }[]>("GET", `/nests/${nest.id}/media`).then(setItems).catch((e) => setError(errText(e)));
  }, [nest.id]);
  if (error) return <p className="error nest-pane">{error}</p>;
  if (!items) return <p className="muted nest-pane">…</p>;
  if (!items.length) return <p className="muted nest-pane nest-empty">{t("nests.media.empty")}</p>;
  return (
    <div className="nest-pane nest-media">
      <Attachments items={items.map((i) => i.attachment)} />
    </div>
  );
}

/* ---------- Members ---------- */

export function NestMembers({ nest }: { nest: Nest }) {
  const { t } = useT();
  const { state } = useApp();
  const [adding, setAdding] = useState(false);
  const isOwner = nest.owner_id === state.me?.id;
  const remove = (id: string) => api("DELETE", `/nests/${nest.id}/members/${id}`).catch(() => {});
  return (
    <aside className="member-list nest-members" aria-label={t("nests.members")}>
      <div className="row nest-members-head">
        <h3 className="category grow">{t("nests.members_count", { count: nest.members.length })}</h3>
        <button className="icon-button" onClick={() => setAdding(true)} title={t("nests.add_people")} aria-label={t("nests.add_people")}>
          <UserPlus />
        </button>
      </div>
      <ul>
        {nest.members.map((u) => (
          <li key={u.id} className="member row">
            <Avatar user={u} size={32} status={state.presences[u.id] ?? (u.id === state.me?.id ? "online" : "offline")} />
            <span className="truncate grow">{displayName(u)}</span>
            {u.id === nest.owner_id && <Crown className="owner-crown" aria-label={t("nests.owner")} />}
            {isOwner && u.id !== state.me?.id && (
              <button className="icon-button" onClick={() => remove(u.id)} title={t("nests.remove_person")} aria-label={t("nests.remove_person")}>
                <X />
              </button>
            )}
          </li>
        ))}
      </ul>
      {adding && <AddPeople nest={nest} onClose={() => setAdding(false)} />}
    </aside>
  );
}

function AddPeople({ nest, onClose }: { nest: Nest; onClose: () => void }) {
  const { t } = useT();
  const { state, dispatch } = useApp();
  const [error, setError] = useState("");
  const [q, setQ] = useState("");
  const inNest = new Set(nest.members.map((m) => m.id));
  const serverMembers = nest.server_id ? state.members[nest.server_id] : undefined;
  useEffect(() => {
    if (nest.server_id && !serverMembers)
      api<any[]>("GET", `/servers/${nest.server_id}/members?limit=1000`)
        .then((m) => dispatch({ type: "members", serverId: nest.server_id!, members: m }))
        .catch(() => {});
  }, [nest.server_id, serverMembers, dispatch]);
  const people = (nest.server_id ? (serverMembers ?? []).map((m) => m.user) : Object.values(state.relationships).filter((r) => r.type === 1).map((r) => r.user))
    .filter((u) => !inNest.has(u.id) && !u.bot)
    .filter((u) => !q || displayName(u).toLowerCase().includes(q.toLowerCase()) || u.username.toLowerCase().includes(q.toLowerCase()))
    .slice(0, 50);
  const add = (id: string) => api("PUT", `/nests/${nest.id}/members/${id}`).catch((e) => setError(errText(e)));
  return (
    <Modal title={t("nests.add_people")} onClose={onClose}>
      <div className="stack">
        <p className="muted small">{t(nest.server_id ? "nests.add_hint_server" : "nests.add_hint")}</p>
        <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("nests.search_people")} aria-label={t("nests.search_people")} autoFocus />
        <ul className="settings-list">
          {people.map((u) => (
            <li key={u.id}>
              <Avatar user={u} size={28} />
              <span className="grow truncate">{displayName(u)}</span>
              <button onClick={() => add(u.id)}><Plus aria-hidden="true" /> {t("nests.add")}</button>
            </li>
          ))}
          {!people.length && <li className="muted">{t("nests.no_one_to_add")}</li>}
        </ul>
        {error && <p className="error" role="alert">{error}</p>}
      </div>
    </Modal>
  );
}

/* ---------- Create and settings ---------- */

export function CreateNestModal({ serverId, onClose }: { serverId?: string; onClose: () => void }) {
  const { t } = useT();
  const { state, setView } = useApp();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [color, setColor] = useState(0);
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const friends = Object.values(state.relationships).filter((r) => r.type === 1).map((r) => r.user);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const n = await api<Nest>("POST", "/nests", { name, description: description || undefined, color, server_id: serverId, open, member_ids: picked });
      setView({ kind: "nest", nestId: n.id });
      onClose();
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal title={t("nests.create")} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        <p className="muted small">{t(serverId ? "nests.create_hint_server" : "nests.create_hint")}</p>
        <label>
          {t("nests.name")}
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required autoFocus />
        </label>
        <label>
          {t("nests.description")}
          <input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={500} />
        </label>
        <ColorPicker value={color} onChange={setColor} />
        {serverId ? (
          <label className="switch-row">
            <span>
              <span className="switch-label">{t("nests.open")}</span>
              <span className="switch-hint">{t("nests.open_hint")}</span>
            </span>
            <input type="checkbox" role="switch" className="switch" checked={open} onChange={(e) => setOpen(e.target.checked)} />
          </label>
        ) : (
          friends.length > 0 && (
            <fieldset className="stack nest-pick">
              <legend className="muted small">{t("nests.pick_friends")}</legend>
              {friends.map((u) => (
                <label key={u.id} className="row">
                  <input type="checkbox" checked={picked.includes(u.id)} onChange={(e) => setPicked((cur) => (e.target.checked ? [...cur, u.id] : cur.filter((x) => x !== u.id)))} />
                  <Avatar user={u} size={24} /> {displayName(u)}
                </label>
              ))}
            </fieldset>
          )
        )}
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit" disabled={busy || !name.trim()}>{t("nests.create")}</button>
      </form>
    </Modal>
  );
}

function ColorPicker({ value, onChange }: { value: number; onChange: (c: number) => void }) {
  const { t } = useT();
  return (
    <div className="nest-colors" role="radiogroup" aria-label={t("nests.color")}>
      {NEST_COLORS.map((c, i) => (
        <button
          type="button"
          key={c}
          role="radio"
          aria-checked={value === i}
          aria-label={`${t("nests.color")} ${i + 1}`}
          className={value === i ? "on" : ""}
          style={{ background: c }}
          onClick={() => onChange(i)}
        >
          {value === i && <Check aria-hidden="true" />}
        </button>
      ))}
    </div>
  );
}

function NestSettings({ nest, canManage, onClose }: { nest: Nest; canManage: boolean; onClose: () => void }) {
  const { t } = useT();
  const { state, setView } = useApp();
  const [name, setName] = useState(nest.name);
  const [description, setDescription] = useState(nest.description ?? "");
  const [color, setColor] = useState(nest.color);
  const [open, setOpen] = useState(nest.open);
  const [error, setError] = useState("");
  const save = async () => {
    try {
      await api("PATCH", `/nests/${nest.id}`, { name, description, color, open });
      onClose();
    } catch (e) {
      setError(errText(e));
    }
  };
  const leave = async () => {
    if (!confirm(t("nests.leave_confirm", { name: nest.name }))) return;
    await api("DELETE", `/nests/${nest.id}/members/@me`).catch((e) => setError(errText(e)));
    setView({ kind: "home" });
  };
  const remove = async () => {
    if (!confirm(t("nests.delete_confirm", { name: nest.name }))) return;
    await api("DELETE", `/nests/${nest.id}`).catch((e) => setError(errText(e)));
    setView({ kind: "home" });
  };
  return (
    <Modal title={t("nests.settings")} onClose={onClose}>
      <div className="stack">
        {canManage ? (
          <>
            <label>
              {t("nests.name")}
              <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} />
            </label>
            <label>
              {t("nests.description")}
              <input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={500} />
            </label>
            <ColorPicker value={color} onChange={setColor} />
            {nest.server_id && (
              <label className="switch-row">
                <span>
                  <span className="switch-label">{t("nests.open")}</span>
                  <span className="switch-hint">{t("nests.open_hint")}</span>
                </span>
                <input type="checkbox" role="switch" className="switch" checked={open} onChange={(e) => setOpen(e.target.checked)} />
              </label>
            )}
            <button className="primary" onClick={save}>{t("common.chat.save")}</button>
          </>
        ) : (
          <p className="muted">{t("nests.owner_is", { name: displayName(nest.members.find((m) => m.id === nest.owner_id)) || "?" })}</p>
        )}
        {error && <p className="error" role="alert">{error}</p>}
        <hr />
        <div className="row">
          <button className="danger" onClick={leave}>{t("nests.leave")}</button>
          {nest.owner_id === state.me?.id && (
            <button className="danger-bg" onClick={remove}>{t("nests.delete")}</button>
          )}
        </div>
      </div>
    </Modal>
  );
}

/* ---------- Sidebar lists ---------- */

/** Nests in the sidebar: standalone ones on Home, or this server's. */
export function SidebarNests({ serverId }: { serverId?: string }) {
  const { t } = useT();
  const { state, view, setView } = useApp();
  const [creating, setCreating] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  const mine = Object.values(state.nests)
    .filter((n) => (serverId ? n.server_id === serverId : !n.server_id))
    .sort((a, b) => a.name.localeCompare(b.name));
  return (
    <>
      <h3 className="category">
        <span className="truncate grow">{t("nests.title")}</span>
        {serverId && (
          <button className="icon-button channel-gear always" onClick={() => setBrowsing(true)} title={t("nests.browse")} aria-label={t("nests.browse")}>
            <Bird />
          </button>
        )}
        <button className="icon-button channel-gear always" onClick={() => setCreating(true)} title={t("nests.create")} aria-label={t("nests.create")}>
          <Plus />
        </button>
      </h3>
      <ul>
        {mine.map((n) => {
          const active = view.kind === "nest" && view.nestId === n.id;
          const inRoom = Object.values(state.voice).filter((v) => v.channel_id === n.voice_channel_id).length;
          return (
            <li key={n.id}>
              <button className={`channel ${active ? "active" : ""}`} onClick={() => setView({ kind: "nest", nestId: n.id })} aria-current={active ? "page" : undefined}>
                <NestIcon nest={n} size={22} />
                <span className="truncate grow">{n.name}</span>
                {inRoom > 0 && (
                  <span className="muted small nest-live" title={t("nests.in_voice", { count: inRoom })}>
                    <Volume2 aria-hidden="true" /> {inRoom}
                  </span>
                )}
              </button>
            </li>
          );
        })}
        {!mine.length && <li className="muted small nest-sidebar-empty">{t("nests.sidebar_empty")}</li>}
      </ul>
      {creating && <CreateNestModal serverId={serverId} onClose={() => setCreating(false)} />}
      {browsing && serverId && <BrowseNests serverId={serverId} onClose={() => setBrowsing(false)} />}
    </>
  );
}

function BrowseNests({ serverId, onClose }: { serverId: string; onClose: () => void }) {
  const { t } = useT();
  const { state, setView } = useApp();
  const [list, setList] = useState<Nest[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    api<Nest[]>("GET", `/servers/${serverId}/nests`).then(setList).catch((e) => setError(errText(e)));
  }, [serverId]);
  const join = async (n: Nest) => {
    try {
      await api("PUT", `/nests/${n.id}/members/@me`);
      setView({ kind: "nest", nestId: n.id });
      onClose();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <Modal title={t("nests.browse")} onClose={onClose}>
      <div className="stack">
        {!list && !error && <p className="muted">…</p>}
        {list && !list.length && <p className="muted">{t("nests.browse_empty")}</p>}
        <ul className="settings-list">
          {list?.map((n) => (
            <li key={n.id}>
              <NestIcon nest={n} size={32} />
              <span className="grow">
                <strong>{n.name}</strong>
                <span className="muted small block">{n.description || t("nests.members_count", { count: n.members.length })}</span>
              </span>
              {state.nests[n.id] ? (
                <button onClick={() => { setView({ kind: "nest", nestId: n.id }); onClose(); }}>{t("nests.open_nest")}</button>
              ) : (
                <button className="primary" onClick={() => join(n)}>{t("nests.join")}</button>
              )}
            </li>
          ))}
        </ul>
        {error && <p className="error" role="alert">{error}</p>}
      </div>
    </Modal>
  );
}
