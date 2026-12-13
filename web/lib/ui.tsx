"use client";

import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";

export type Theme = "dark" | "midnight" | "light" | "system";
export const THEMES: Theme[] = ["dark", "midnight", "light", "system"];
const THEME_KEY = "phoenix_theme";
const MEMBERS_KEY = "phoenix_show_members";

/** Runs before React to avoid a flash of the wrong theme. Keep in sync with applyTheme. */
export const THEME_BOOT = `try{var t=localStorage.getItem("${THEME_KEY}")||"dark";document.documentElement.dataset.theme=t==="system"?(matchMedia("(prefers-color-scheme: light)").matches?"light":"dark"):t}catch(e){}`;

function applyTheme(t: Theme) {
  const resolved = t === "system" ? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : t;
  document.documentElement.dataset.theme = resolved;
}

interface UiCtx {
  /** Phones: the server and channel drawer. */
  navOpen: boolean;
  setNavOpen: (v: boolean) => void;
  /** Phones: the member list or thread drawer. */
  sideOpen: boolean;
  setSideOpen: (v: boolean) => void;
  /** Wide screens: whether the member list is shown. */
  showMembers: boolean;
  toggleMembers: () => void;
  theme: Theme;
  setTheme: (t: Theme) => void;
  /** The Ctrl+K quick switcher. */
  switcher: boolean;
  setSwitcher: (v: boolean) => void;
  /** Message search shown in the side panel, or null. */
  search: SearchState | null;
  setSearch: (s: SearchState | null) => void;
  /** The user settings screen, open at a section, or null when closed. */
  settings: string | null;
  openSettings: (section?: string) => void;
  closeSettings: () => void;
}

export interface SearchState {
  /** What was typed, including filters like from:name or has:link. */
  query: string;
  serverId?: string;
  channelId?: string;
}

const Ctx = createContext<UiCtx | null>(null);

export const isPhone = () => typeof window !== "undefined" && window.matchMedia("(max-width: 768px)").matches;

export function UiProvider({ children }: { children: ReactNode }) {
  const [navOpen, setNavOpen] = useState(false);
  const [sideOpen, setSideOpen] = useState(false);
  const [showMembers, setShowMembers] = useState(true);
  const [theme, setThemeState] = useState<Theme>("dark");
  const [settings, setSettings] = useState<string | null>(null);
  const [search, setSearchState] = useState<SearchState | null>(null);
  const [switcher, setSwitcher] = useState(false);
  const setSearch = useCallback((s: SearchState | null) => {
    setSearchState(s);
    if (s && isPhone()) setSideOpen(true);
  }, []);
  const openSettings = useCallback((section?: string) => setSettings(section ?? "account"), []);
  const closeSettings = useCallback(() => setSettings(null), []);
  useEffect(() => {
    setShowMembers(localStorage.getItem(MEMBERS_KEY) !== "0");
    const saved = (localStorage.getItem(THEME_KEY) as Theme) || "dark";
    setThemeState(THEMES.includes(saved) ? saved : "dark");
  }, []);
  useEffect(() => {
    if (theme !== "system") return;
    const mq = matchMedia("(prefers-color-scheme: light)");
    const on = () => applyTheme("system");
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, [theme]);
  const setTheme = useCallback((t: Theme) => {
    localStorage.setItem(THEME_KEY, t);
    setThemeState(t);
    applyTheme(t);
  }, []);
  const toggleMembers = useCallback(() => {
    if (isPhone()) {
      setSideOpen((v) => !v);
      return;
    }
    setShowMembers((v) => {
      localStorage.setItem(MEMBERS_KEY, v ? "0" : "1");
      return !v;
    });
  }, []);
  return (
    <Ctx.Provider value={{ navOpen, setNavOpen, sideOpen, setSideOpen, showMembers, toggleMembers, theme, setTheme, settings, openSettings, closeSettings, search, setSearch, switcher, setSwitcher }}>{children}</Ctx.Provider>
  );
}

export function useUi(): UiCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("useUi outside UiProvider");
  return c;
}
