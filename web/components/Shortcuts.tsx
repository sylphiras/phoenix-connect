"use client";

import { useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { railLayout } from "@/lib/folders";
import { isUnread, type State } from "@/lib/store";
import { ChannelType, type Channel } from "@/lib/types";
import { useApp, type View } from "./AppContext";
import { Modal } from "./Modal";

/** Every shortcut, grouped like the list people know. Keys match locale keys (common.usettings.kb_*). */
export const KEYBIND_GROUPS: { group: string; keys: [string, string[]][] }[] = [
  {
    group: "navigation",
    keys: [
      ["quick_switcher", ["Ctrl", "K"]],
      ["prev_channel", ["Alt", "↑"]],
      ["next_channel", ["Alt", "↓"]],
      ["prev_unread", ["Alt", "Shift", "↑"]],
      ["next_unread", ["Alt", "Shift", "↓"]],
      ["prev_server", ["Ctrl", "Alt", "↑"]],
      ["next_server", ["Ctrl", "Alt", "↓"]],
      ["mark_server_read", ["Shift", "Esc"]],
      ["toggle_members", ["Ctrl", "Shift", "U"]],
      ["open_settings", ["Ctrl", ","]],
      ["shortcuts", ["Ctrl", "/"]],
    ],
  },
  {
    group: "chat",
    keys: [
      ["focus_composer", ["Tab"]],
      ["edit_last", ["↑"]],
      ["emoji_picker", ["Ctrl", "E"]],
      ["sticker_picker", ["Ctrl", "S"]],
      ["send", ["Enter"]],
      ["new_line", ["Shift", "Enter"]],
      ["close", ["Esc"]],
    ],
  },
  {
    group: "voice",
    keys: [
      ["toggle_mute", ["Ctrl", "Shift", "M"]],
      ["toggle_deafen", ["Ctrl", "Shift", "D"]],
    ],
  },
];

/** The text channels of a server (or your DMs) in sidebar order, for Alt+Up and Alt+Down. */
function channelOrder(state: State, view: View): { list: Channel[]; current?: string } {
  if (view.kind === "server") {
    const s = state.servers[view.serverId];
    if (!s) return { list: [] };
    const ok = (c: Channel) => c.type !== ChannelType.CATEGORY && c.type !== ChannelType.VOICE && c.type !== ChannelType.STAGE;
    const loose = s.channels.filter((c) => !c.parent_id && ok(c));
    const cats = s.channels.filter((c) => c.type === ChannelType.CATEGORY);
    return { list: [...loose, ...cats.flatMap((cat) => s.channels.filter((c) => c.parent_id === cat.id && ok(c)))], current: view.channelId };
  }
  if (view.kind === "home") {
    const list = Object.values(state.dms).sort((a, b) => (BigInt(b.last_message_id ?? b.id) > BigInt(a.last_message_id ?? a.id) ? 1 : -1));
    return { list, current: view.dmId };
  }
  return { list: [] };
}

const go = (setView: (v: View) => void, view: View, c: Channel) =>
  c.server_id ? setView({ kind: "server", serverId: c.server_id, channelId: c.id }) : setView({ kind: "home", dmId: c.id });

/** Open the shortcut list (Ctrl+/) and run the navigation shortcuts. */
export function ShortcutsModal() {
  const { t } = useT();
  const { state, view, setView } = useApp();
  const [open, setOpen] = useState(false);
  const live = useRef({ state, view });
  live.current = { state, view };

  useEffect(() => {
    const typing = (el: Element | null) => !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || (el as HTMLElement).isContentEditable);
    const key = (e: KeyboardEvent) => {
      const { state, view } = live.current;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key === "/") {
        e.preventDefault();
        setOpen((o) => !o);
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      const up = e.key === "ArrowUp";
      const down = e.key === "ArrowDown";
      if ((up || down) && e.altKey && !mod) {
        e.preventDefault();
        const { list, current } = channelOrder(state, view);
        if (!list.length) return;
        const at = list.findIndex((c) => c.id === current);
        const step = down ? 1 : -1;
        if (e.shiftKey) {
          // Next or previous channel with something new, wrapping around.
          for (let i = 1; i <= list.length; i++) {
            const c = list[(at + step * i + list.length * 2) % list.length];
            if (isUnread(state, c)) return go(setView, view, c);
          }
          return;
        }
        const next = list[(at + step + list.length) % list.length];
        if (next) go(setView, view, next);
        return;
      }
      if ((up || down) && e.altKey && mod) {
        e.preventDefault();
        const order = railLayout(state.me?.settings?.server_folders, state.serverOrder).flatMap((f) => f.server_ids).filter((id) => state.servers[id]);
        const list: (string | null)[] = [null, ...order];
        const cur = view.kind === "server" ? view.serverId : null;
        const at = list.indexOf(cur);
        const next = list[(at + (down ? 1 : -1) + list.length) % list.length];
        setView(next ? { kind: "server", serverId: next } : { kind: "home" });
        return;
      }
      if (e.key === "Escape" && e.shiftKey && view.kind === "server") {
        e.preventDefault();
        api("POST", `/servers/${view.serverId}/ack`).catch(() => {});
        return;
      }
      if (mod && !e.shiftKey && !e.altKey && (e.code === "KeyE" || e.code === "KeyS")) {
        if (!document.querySelector("[data-composer]")) return;
        e.preventDefault();
        window.dispatchEvent(new CustomEvent("phoenix:composer", { detail: e.code === "KeyE" ? "emoji" : "sticker" }));
        return;
      }
      // Start typing anywhere to write a message, like Discord.
      if (!mod && !e.altKey && !typing(document.activeElement) && (e.key === "Tab" || (e.key.length === 1 && e.key !== " "))) {
        const box = document.querySelector<HTMLTextAreaElement>("textarea[data-composer]");
        if (!box) return;
        if (e.key === "Tab") e.preventDefault();
        box.focus();
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [setView]);

  if (!open) return null;
  const mac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
  return (
    <Modal title={t("common.usettings.shortcuts_title")} onClose={() => setOpen(false)}>
      <div className="shortcut-groups" tabIndex={0} role="region" aria-label={t("common.usettings.shortcuts_title")}>
        {KEYBIND_GROUPS.map((g) => (
          <section key={g.group}>
            <h3 className="label-text">{t(`common.usettings.kb_group_${g.group}`)}</h3>
            <ul className="keybinds">
              {g.keys.map(([k, keys]) => (
                <li key={k}>
                  <span>{t(`common.usettings.kb_${k}`)}</span>
                  <span className="keys">
                    {keys.map((x) => (
                      <kbd key={x}>{mac && x === "Ctrl" ? "Cmd" : mac && x === "Alt" ? "Option" : x}</kbd>
                    ))}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </Modal>
  );
}
