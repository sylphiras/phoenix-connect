"use client";

import { isNative, nativeNotify } from "@/lib/native";
import { useEffect, useRef } from "react";
import { useT } from "@/lib/i18n";
import { clock, useSettings } from "@/lib/settings";
import { THEMES, useUi, type Theme } from "@/lib/ui";
import { useVoice } from "@/lib/voice";
import { ChannelType, displayName, type Message } from "@/lib/types";
import { useApp } from "./AppContext";
import { mentionsMe } from "@/lib/store";
import { shouldNotify } from "@/lib/notify";

/** Applies synced settings to the page, and runs notifications and global shortcuts. Renders nothing. */
export function Effects() {
  const { state, view, setView, status } = useApp();
  const { settings } = useSettings();
  const ui = useUi();
  const { locale, locales, setLocale } = useT();
  const voice = useVoice();

  // Appearance
  useEffect(() => {
    const root = document.documentElement;
    root.style.setProperty("--font-size", `${settings.font_size}px`);
    root.toggleAttribute("data-compact", settings.compact);
    root.toggleAttribute("data-reduce-motion", settings.reduced_motion);
    root.toggleAttribute("data-hide-embeds", !settings.show_embeds);
    root.toggleAttribute("data-hide-reactions", settings.show_reactions === false);
    root.toggleAttribute("data-reveal-spoilers", !!settings.reveal_spoilers);
    root.toggleAttribute("data-streamer", !!settings.streamer_mode);
    clock.h24 = settings.time_24h;
  }, [settings.font_size, settings.compact, settings.reduced_motion, settings.show_embeds, settings.show_reactions, settings.reveal_spoilers, settings.streamer_mode, settings.time_24h]);

  // Theme and language follow you between devices.
  const synced = state.me?.settings;
  useEffect(() => {
    const th = synced?.theme as Theme | undefined;
    if (th && THEMES.includes(th) && th !== ui.theme) ui.setTheme(th);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [synced?.theme]);
  useEffect(() => {
    const l = synced?.locale;
    if (l && l !== locale && locales.some((x) => x.code === l)) setLocale(l);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [synced?.locale, locales]);

  // Notifications
  const live = useRef({ state, view, settings, status });
  live.current = { state, view, settings, status };
  useEffect(() => {
    let audio: AudioContext | null = null;
    const ping = () => {
      try {
        audio ??= new AudioContext();
        const o = audio.createOscillator();
        const g = audio.createGain();
        o.frequency.value = 880;
        g.gain.setValueAtTime(0.08, audio.currentTime);
        g.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + 0.25);
        o.connect(g).connect(audio.destination);
        o.start();
        o.stop(audio.currentTime + 0.25);
      } catch {}
    };
    const on = (e: Event) => {
      const { t, d } = (e as CustomEvent<{ t: string; d: Message & { guild_id?: string } }>).detail;
      if (t !== "MESSAGE_CREATE") return;
      const { state, view, settings, status } = live.current;
      const me = state.me;
      if (!me || d.author?.id === me.id || d.type !== 0) return;
      const dm = state.dms[d.channel_id];
      const mentioned = mentionsMe(state, d);
      const direct = !!dm && (dm.type === ChannelType.DM || dm.type === ChannelType.GROUP_DM);
      if (!shouldNotify(state, d, mentioned)) return;
      if (settings.notifications.mentions_only && !mentioned && dm?.type === ChannelType.GROUP_DM) return;
      const viewing =
        document.visibilityState === "visible" &&
        ((view.kind === "home" && view.dmId === d.channel_id) || (view.kind === "server" && (view.channelId === d.channel_id || view.threadId === d.channel_id)));
      if (viewing) return;
      if (status === "dnd" || settings.streamer_mode) return;
      if (settings.notifications.sounds) ping();
      if (settings.notifications.desktop && isNative()) {
        nativeNotify(displayName(d.author), d.content.slice(0, 200)).catch(() => {});
      } else if (settings.notifications.desktop && typeof Notification !== "undefined" && Notification.permission === "granted") {
        const n = new Notification(displayName(d.author), { body: d.content.slice(0, 200), tag: d.channel_id, icon: d.author?.avatar_url ?? undefined });
        n.onclick = () => {
          window.focus();
          if (direct) setView({ kind: "home", dmId: d.channel_id });
          else {
            const server = Object.values(state.servers).find((s) => s.channels.some((c) => c.id === d.channel_id));
            if (server) setView({ kind: "server", serverId: server.id, channelId: d.channel_id });
          }
          n.close();
        };
      }
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [setView]);

  // Global shortcuts
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod) return;
      if (e.key.toLowerCase() === "k" && !e.shiftKey) {
        e.preventDefault();
        ui.setSwitcher(!ui.switcher);
      } else if (e.key === ",") {
        e.preventDefault();
        if (ui.settings) ui.closeSettings();
        else ui.openSettings();
      } else if (e.shiftKey && e.code === "KeyM" && voice.room) {
        e.preventDefault();
        voice.toggleMute();
      } else if (e.shiftKey && e.code === "KeyD" && voice.room) {
        e.preventDefault();
        voice.toggleDeafen();
      } else if (e.shiftKey && e.code === "KeyU") {
        e.preventDefault();
        ui.toggleMembers();
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [ui, voice]);

  return null;
}
