import type { ServerFolder } from "./types";

/** The rail as folders, with servers you joined since last arranging it added at the end. */
export function railLayout(saved: ServerFolder[] | undefined, serverOrder: string[]): ServerFolder[] {
  const known = new Set(serverOrder);
  const seen = new Set<string>();
  const out: ServerFolder[] = [];
  for (const f of saved ?? []) {
    const ids = f.server_ids.filter((id) => known.has(id) && !seen.has(id));
    ids.forEach((id) => seen.add(id));
    if (!ids.length) continue;
    out.push({ ...f, server_ids: ids });
  }
  for (const id of serverOrder) if (!seen.has(id)) out.push({ id: null, server_ids: [id] });
  return out;
}

export type Drag = { kind: "server"; id: string } | { kind: "folder"; id: string };
/** Where something was dropped: before or after a rail item, into it (making or joining a folder), or next to a server inside a folder. */
export type Drop =
  | { kind: "edge"; index: number; after: boolean }
  | { kind: "into"; index: number }
  | { kind: "inside"; folderIndex: number; serverId: string; after: boolean };

const newId = () => Math.random().toString(36).slice(2, 10);

function without(list: ServerFolder[], serverId: string): ServerFolder[] {
  return list.map((f) => ({ ...f, server_ids: f.server_ids.filter((x) => x !== serverId) })).filter((f) => f.server_ids.length > 0);
}

export function applyDrop(list: ServerFolder[], drag: Drag, drop: Drop): ServerFolder[] {
  // Remember which item the drop pointed at, since removing the dragged thing shifts indexes.
  const anchor = drop.kind === "inside" ? list[drop.folderIndex] : list[drop.index];
  if (!anchor) return list;
  if (drop.kind === "inside" && drag.kind === "server" && drop.serverId === drag.id) return list;
  let moving: ServerFolder;
  let rest: ServerFolder[];
  if (drag.kind === "folder") {
    moving = list.find((f) => f.id === drag.id)!;
    if (!moving || moving === anchor) return list;
    if (drop.kind !== "edge") return list; // folders can't go inside folders
    rest = list.filter((f) => f !== moving);
  } else {
    if (anchor.server_ids.length === 1 && anchor.server_ids[0] === drag.id && anchor.id === null) return list;
    moving = { id: null, server_ids: [drag.id] };
    rest = without(list, drag.id);
  }
  const anchorKey = anchor.id ?? anchor.server_ids.find((x) => !(drag.kind === "server" && x === drag.id));
  const at = rest.findIndex((f) => (anchor.id ? f.id === anchor.id : f.id === null && f.server_ids[0] === anchorKey));
  if (at === -1) return list;
  if (drop.kind === "edge") {
    const copy = [...rest];
    copy.splice(drop.after ? at + 1 : at, 0, moving);
    return copy;
  }
  const target = rest[at];
  const copy = [...rest];
  if (drop.kind === "into") {
    copy[at] = target.id ? { ...target, server_ids: [...target.server_ids, drag.id] } : { id: newId(), name: null, color: null, server_ids: [...target.server_ids, drag.id] };
    return copy;
  }
  const ids = [...target.server_ids];
  const i = ids.indexOf(drop.serverId);
  ids.splice(drop.after ? i + 1 : i, 0, drag.id);
  copy[at] = { ...target, server_ids: ids };
  return copy;
}

/** Keyboard and menu friendly moves. */
export function moveServer(list: ServerFolder[], serverId: string, dir: -1 | 1): ServerFolder[] {
  const fi = list.findIndex((f) => f.server_ids.includes(serverId));
  if (fi === -1) return list;
  const f = list[fi];
  if (f.id && f.server_ids.length > 1) {
    const ids = [...f.server_ids];
    const i = ids.indexOf(serverId);
    const j = i + dir;
    if (j < 0 || j >= ids.length) return list;
    [ids[i], ids[j]] = [ids[j], ids[i]];
    const copy = [...list];
    copy[fi] = { ...f, server_ids: ids };
    return copy;
  }
  const j = fi + dir;
  if (j < 0 || j >= list.length) return list;
  const copy = [...list];
  [copy[fi], copy[j]] = [copy[j], copy[fi]];
  return copy;
}

export function newFolderWith(list: ServerFolder[], serverId: string): ServerFolder[] {
  return list.map((f) => (f.id === null && f.server_ids[0] === serverId ? { id: newId(), name: null, color: null, server_ids: [serverId] } : f));
}

export function removeFromFolder(list: ServerFolder[], serverId: string): ServerFolder[] {
  const fi = list.findIndex((f) => f.id && f.server_ids.includes(serverId));
  if (fi === -1) return list;
  const rest = without(list, serverId);
  const at = Math.min(fi + 1, rest.length);
  const copy = [...rest];
  copy.splice(at, 0, { id: null, server_ids: [serverId] });
  return copy;
}
