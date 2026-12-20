"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { Server, ServerFolder } from "@/lib/types";
import { applyDrop, moveServer, newFolderWith, railLayout, removeFromFolder, type Drag } from "@/lib/folders";
import { hexColor, useSettings } from "@/lib/settings";
import { useApp } from "./AppContext";
import { ServerIcon } from "./Avatar";
import { Modal } from "./Modal";
import { DiscordImport } from "./DiscordImport";
import { mentionCount, serverUnread } from "@/lib/store";
import { MentionBadge } from "./Sidebar";
import { Compass, Folder, Plus } from "lucide-react";
import { Logo } from "./Logo";

export function ServerRail() {
  const { state, view, setView } = useApp();
  const { t } = useT();
  const { settings, update } = useSettings();
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [drag, setDrag] = useState<Drag | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; serverId?: string; folder?: ServerFolder } | null>(null);
  const [editFolder, setEditFolder] = useState<ServerFolder | null>(null);
  const dmMentions = Object.keys(state.dms).reduce((n, id) => n + mentionCount(state, id), 0);
  const layout = useMemo(() => railLayout(state.me?.settings?.server_folders, state.serverOrder), [state.me?.settings?.server_folders, state.serverOrder]);
  useEffect(() => {
    try {
      setOpen(new Set(JSON.parse(localStorage.getItem("phoenix_open_folders") ?? "[]")));
    } catch {}
  }, []);
  const toggle = (id: string) =>
    setOpen((cur) => {
      const next = new Set(cur);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      localStorage.setItem("phoenix_open_folders", JSON.stringify([...next]));
      return next;
    });
  const save = (next: ServerFolder[]) => update({ server_folders: next });

  // Drag and drop: the top and bottom quarter of an item mean "before" and "after"; the middle means "into".
  const zone = (e: React.DragEvent, allowInto: boolean): "before" | "after" | "into" => {
    const r = e.currentTarget.getBoundingClientRect();
    const y = (e.clientY - r.top) / r.height;
    if (!allowInto) return y < 0.5 ? "before" : "after";
    return y < 0.25 ? "before" : y > 0.75 ? "after" : "into";
  };
  const over = (key: string, allowInto: boolean) => (e: React.DragEvent) => {
    if (!drag) return;
    e.preventDefault();
    setHint(`${key}:${zone(e, allowInto && drag.kind === "server")}`);
  };
  const dropOn = (index: number, allowInto: boolean) => (e: React.DragEvent) => {
    if (!drag) return;
    e.preventDefault();
    const z = zone(e, allowInto && drag.kind === "server");
    save(applyDrop(layout, drag, z === "into" ? { kind: "into", index } : { kind: "edge", index, after: z === "after" }));
    setDrag(null);
    setHint(null);
  };
  const dropInside = (folderIndex: number, serverId: string) => (e: React.DragEvent) => {
    if (!drag || drag.kind !== "server") return;
    e.preventDefault();
    e.stopPropagation();
    save(applyDrop(layout, drag, { kind: "inside", folderIndex, serverId, after: zone(e, false) === "after" }));
    setDrag(null);
    setHint(null);
  };

  const serverButton = (id: string, key: string, onDragOver: (e: React.DragEvent) => void, onDrop: (e: React.DragEvent) => void) => {
    const s = state.servers[id];
    if (!s) return null;
    const active = view.kind === "server" && view.serverId === id;
    const u = serverUnread(state, s);
    return (
      <li key={id} className={`${u.unread ? "unread" : ""} ${hint?.startsWith(key + ":") ? "drop-" + hint.split(":")[1] : ""}`}>
        <button
          className={`rail-item ${active ? "active" : ""}`}
          draggable
          onDragStart={(e) => {
            e.dataTransfer.effectAllowed = "move";
            e.dataTransfer.setData("text/plain", s.name);
            setDrag({ kind: "server", id });
          }}
          onDragEnd={() => {
            setDrag(null);
            setHint(null);
          }}
          onDragOver={onDragOver}
          onDragLeave={() => setHint(null)}
          onDrop={onDrop}
          onClick={() => setView({ kind: "server", serverId: id })}
          onContextMenu={(e) => {
            e.preventDefault();
            setMenu({ x: e.clientX, y: e.clientY, serverId: id });
          }}
          aria-current={active ? "page" : undefined}
          title={s.name}
        >
          {/* The name is the button's text for screen readers; the initials are only a picture. */}
          <span className="sr-only">{s.name}</span>
          <ServerIcon name={s.name} icon={s.icon_url} />
          <MentionBadge count={u.mentions} />
        </button>
      </li>
    );
  };

  return (
    <nav className="server-rail" aria-label={t("common.nav.servers")}>
      <button
        className={`rail-item home ${view.kind === "home" ? "active" : ""}`}
        onClick={() => setView({ kind: "home" })}
        aria-label={t("common.nav.home")}
        aria-current={view.kind === "home" ? "page" : undefined}
        title={t("common.nav.home")}
      >
        <Logo size={28} />
        <MentionBadge count={dmMentions} />
      </button>
      <div className="rail-sep" />
      <ul>
        {layout.map((f, index) => {
          if (!f.id) return serverButton(f.server_ids[0], `top-${index}`, over(`top-${index}`, true), dropOn(index, true));
          const isOpen = open.has(f.id);
          const folderKey = `folder-${f.id}`;
          let mentions = 0;
          let unread = false;
          for (const id of f.server_ids) {
            const s = state.servers[id];
            if (!s) continue;
            const u = serverUnread(state, s);
            mentions += u.mentions;
            unread ||= u.unread;
          }
          const activeInside = view.kind === "server" && f.server_ids.includes(view.serverId);
          const color = hexColor(f.color) ?? "var(--accent)";
          return (
            <li key={f.id} className={`rail-folder ${isOpen ? "open" : ""} ${!isOpen && unread ? "unread" : ""} ${hint?.startsWith(folderKey + ":") ? "drop-" + hint.split(":")[1] : ""}`} style={{ "--folder": color } as React.CSSProperties}>
              <button
                className={`rail-item folder-button ${!isOpen && activeInside ? "active" : ""}`}
                draggable
                onDragStart={(e) => {
                  e.dataTransfer.effectAllowed = "move";
                  e.dataTransfer.setData("text/plain", f.name ?? "folder");
                  setDrag({ kind: "folder", id: f.id! });
                }}
                onDragEnd={() => {
                  setDrag(null);
                  setHint(null);
                }}
                onDragOver={over(folderKey, true)}
                onDragLeave={() => setHint(null)}
                onDrop={dropOn(index, true)}
                onClick={() => toggle(f.id!)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ x: e.clientX, y: e.clientY, folder: f });
                }}
                aria-expanded={isOpen}
                aria-label={f.name || t("common.folders.unnamed")}
                title={f.name || t("common.folders.unnamed")}
              >
                {isOpen ? (
                  <Folder className="folder-glyph" aria-hidden="true" />
                ) : (
                  <span className="folder-minis" aria-hidden="true">
                    {f.server_ids.slice(0, 4).map((id) => {
                      const s = state.servers[id];
                      return s ? <ServerIcon key={id} name={s.name} icon={s.icon_url} size={18} /> : null;
                    })}
                  </span>
                )}
                {!isOpen && <MentionBadge count={mentions} />}
              </button>
              {isOpen && <ul className="folder-servers">{f.server_ids.map((id) => serverButton(id, `in-${f.id}-${id}`, over(`in-${f.id}-${id}`, false), dropInside(index, id)))}</ul>}
            </li>
          );
        })}
      </ul>
      <button
        className={`rail-item discover ${view.kind === "discover" ? "active" : ""}`}
        onClick={() => setView({ kind: "discover" })}
        aria-label={t("common.discover.title")}
        aria-current={view.kind === "discover" ? "page" : undefined}
        title={t("common.discover.title")}
      >
        <Compass aria-hidden="true" />
      </button>
      <button className="rail-item add" onClick={() => setAdding(true)} aria-label={t("common.nav.add_server")} title={t("common.nav.add_server")}>
        <Plus aria-hidden="true" />
      </button>
      {adding && <AddServer onClose={() => setAdding(false)} />}
      {menu && (
        <RailMenu
          {...menu}
          layout={layout}
          onSave={save}
          onEditFolder={(f) => setEditFolder(f)}
          onClose={() => setMenu(null)}
        />
      )}
      {editFolder && <FolderModal folder={editFolder} layout={layout} onSave={save} onClose={() => setEditFolder(null)} />}
    </nav>
  );
}

function RailMenu({
  x,
  y,
  serverId,
  folder,
  layout,
  onSave,
  onEditFolder,
  onClose,
}: {
  x: number;
  y: number;
  serverId?: string;
  folder?: ServerFolder;
  layout: ServerFolder[];
  onSave: (l: ServerFolder[]) => void;
  onEditFolder: (f: ServerFolder) => void;
  onClose: () => void;
}) {
  const { t } = useT();
  const ref = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const click = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && onClose();
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("mousedown", click);
    window.addEventListener("keydown", key);
    ref.current?.querySelector("button")?.focus();
    return () => {
      window.removeEventListener("mousedown", click);
      window.removeEventListener("keydown", key);
    };
  }, [onClose]);
  const act = (fn: () => void) => () => {
    fn();
    onClose();
  };
  const inFolder = serverId ? layout.find((f) => f.id && f.server_ids.includes(serverId)) : undefined;
  return (
    <ul ref={ref} className="context-menu" role="menu" style={{ left: x, top: Math.min(y, window.innerHeight - 220) }}>
      {serverId && (
        <>
          <li role="none">
            <button role="menuitem" onClick={act(() => api("POST", `/servers/${serverId}/ack`).catch(() => {}))}>
              {t("common.folders.mark_read")}
            </button>
          </li>
          <li role="none">
            <button role="menuitem" onClick={act(() => onSave(moveServer(layout, serverId, -1)))}>
              {t("common.folders.move_up")}
            </button>
          </li>
          <li role="none">
            <button role="menuitem" onClick={act(() => onSave(moveServer(layout, serverId, 1)))}>
              {t("common.folders.move_down")}
            </button>
          </li>
          <li role="none">
            {inFolder ? (
              <button role="menuitem" onClick={act(() => onSave(removeFromFolder(layout, serverId)))}>
                {t("common.folders.remove_from")}
              </button>
            ) : (
              <button role="menuitem" onClick={act(() => onSave(newFolderWith(layout, serverId)))}>
                {t("common.folders.new_folder")}
              </button>
            )}
          </li>
        </>
      )}
      {folder && (
        <>
          <li role="none">
            <button role="menuitem" onClick={act(() => folder.server_ids.forEach((id) => api("POST", `/servers/${id}/ack`).catch(() => {})))}>
              {t("common.folders.mark_read")}
            </button>
          </li>
          <li role="none">
            <button role="menuitem" onClick={act(() => onEditFolder(folder))}>
              {t("common.folders.settings")}
            </button>
          </li>
        </>
      )}
    </ul>
  );
}

function FolderModal({ folder, layout, onSave, onClose }: { folder: ServerFolder; layout: ServerFolder[]; onSave: (l: ServerFolder[]) => void; onClose: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(folder.name ?? "");
  const [color, setColor] = useState<number | null>(folder.color ?? null);
  const save = () => {
    onSave(layout.map((f) => (f.id === folder.id ? { ...f, name: name.trim() || null, color } : f)));
    onClose();
  };
  const ungroup = () => {
    const at = layout.findIndex((f) => f.id === folder.id);
    const copy = [...layout];
    copy.splice(at, 1, ...folder.server_ids.map((id) => ({ id: null, server_ids: [id] })));
    onSave(copy);
    onClose();
  };
  return (
    <Modal title={t("common.folders.settings")} onClose={onClose}>
      <div className="stack">
        <label>
          {t("common.folders.name")}
          <input value={name} maxLength={32} placeholder={t("common.folders.unnamed")} onChange={(e) => setName(e.target.value)} autoFocus />
        </label>
        <div className="stack tight">
          <span className="label-text">{t("common.folders.color")}</span>
          <div className="row wrap role-colors">
            {[null, 0xff6a00, 0xe0457b, 0x7c5cff, 0x3b82f6, 0x2bb3a3, 0x3ccf8e, 0xf0b232].map((c) => (
              <button key={String(c)} className={`swatch ${color === c ? "active" : ""}`} style={{ background: c == null ? "var(--accent)" : hexColor(c) }} aria-pressed={color === c} aria-label={c == null ? t("common.folders.default_color") : hexColor(c)} onClick={() => setColor(c)} />
            ))}
          </div>
        </div>
        <div className="row">
          <button className="danger" onClick={ungroup}>
            {t("common.folders.ungroup")}
          </button>
          <span className="grow" />
          <button onClick={onClose}>{t("common.usettings.cancel")}</button>
          <button className="primary" onClick={save}>
            {t("common.usettings.done")}
          </button>
        </div>
      </div>
    </Modal>
  );
}

function AddServer({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const { setView } = useApp();
  const router = useRouter();
  const [name, setName] = useState("");
  const [invite, setInvite] = useState("");
  const [error, setError] = useState("");
  const [importing, setImporting] = useState(false);

  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    try {
      const s = await api<Server>("POST", "/servers", { name });
      setView({ kind: "server", serverId: s.id });
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    }
  };

  const join = (e: React.FormEvent) => {
    e.preventDefault();
    const code = invite.trim().split("/").filter(Boolean).pop();
    if (code) router.push(`/invite/${encodeURIComponent(code)}`);
  };

  if (importing) return <DiscordImport onClose={onClose} />;

  return (
    <Modal title={t("common.server.create_title")} onClose={onClose}>
      <p className="muted">{t("common.server.create_hint")}</p>
      <form onSubmit={create} className="stack">
        <label>
          {t("common.server.name")}
          <input value={name} onChange={(e) => setName(e.target.value)} required minLength={2} maxLength={100} autoFocus />
        </label>
        <button className="primary" type="submit">
          {t("common.server.create")}
        </button>
      </form>
      <button className="link import-link" type="button" onClick={() => setImporting(true)}>
        {t("common.import.from_discord")}
      </button>
      <hr />
      <h3>{t("common.server.join_title")}</h3>
      <form onSubmit={join} className="row">
        <input
          value={invite}
          onChange={(e) => setInvite(e.target.value)}
          placeholder="https://chat.example.com/invite/AbCd2345"
          aria-label={t("common.server.join_hint")}
        />
        <button type="submit">{t("common.server.join")}</button>
      </form>
      {error && <p className="error" role="alert">{error}</p>}
    </Modal>
  );
}
