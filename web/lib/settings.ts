"use client";

import { useCallback } from "react";
import { api } from "./api";
import type { Me, UserSettings } from "./types";
import { useApp } from "@/components/AppContext";

/** Defaults for settings that aren't set yet. Privacy defaults match the server's. */
export const DEFAULTS = {
  compact: false,
  font_size: 15,
  time_24h: false,
  reduced_motion: false,
  autoplay_gifs: true,
  show_embeds: true,
  dm_from_server_members: true,
  friend_requests: { everyone: true, mutual_friends: true, mutual_servers: true },
  notifications: { desktop: false, sounds: true, mentions_only: false },
} satisfies UserSettings;

export function withDefaults(s: UserSettings | undefined) {
  const v = s ?? {};
  return {
    ...DEFAULTS,
    ...v,
    friend_requests: { ...DEFAULTS.friend_requests, ...v.friend_requests },
    notifications: { ...DEFAULTS.notifications, ...v.notifications },
  };
}

/** Read your synced settings and change them. Changes show at once and save in the background. */
export function useSettings() {
  const { state, dispatch } = useApp();
  const me = state.me;
  const settings = withDefaults(me?.settings);
  const update = useCallback(
    (patch: Partial<UserSettings>) => {
      if (!me) return;
      dispatch({ type: "dispatch", t: "USER_SETTINGS_UPDATE", d: { ...me.settings, ...patch } });
      api<UserSettings>("PATCH", "/users/@me/settings", patch).catch(() => {
        dispatch({ type: "dispatch", t: "USER_SETTINGS_UPDATE", d: me.settings });
      });
    },
    [me, dispatch],
  );
  return { settings, update };
}

/** Clock preference read by time formatters outside React state. Kept current by SettingsEffects. */
export const clock = { h24: false };

export function formatClock(d: Date) {
  return d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit", hour12: !clock.h24 });
}

export function formatDateTime(d: Date) {
  return d.toLocaleString(undefined, { dateStyle: "short", timeStyle: "short", hour12: !clock.h24 });
}

/** Upload a picture for your profile (avatar or banner) and return its URL. */
export async function uploadMedia(file: File, sound?: { duration: number }): Promise<string> {
  const form = new FormData();
  if (sound) form.append("duration_secs", String(sound.duration));
  form.append("file", file, file.name);
  const res = await fetch(sound ? "/api/v1/media?kind=sound" : "/api/v1/media", {
    method: "POST",
    headers: { authorization: `Bearer ${localStorage.getItem("phoenix_token")}` },
    body: form,
  });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(json?.message ?? `Upload failed (${res.status})`);
  return json.url as string;
}

export async function updateMe(patch: Record<string, unknown>, dispatch: (a: { type: "me"; me: Me }) => void) {
  const me = await api<Me>("PATCH", "/users/@me", patch);
  dispatch({ type: "me", me });
  return me;
}

export function hexColor(n: number | null | undefined) {
  return n == null ? undefined : `#${n.toString(16).padStart(6, "0")}`;
}
