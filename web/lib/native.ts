// The bridge to the Phoenix desktop and mobile apps (apps/ in the repo, built with Tauri).
// In a normal browser `native` is null and everything here does nothing.

/** Rich presence, in Discord's shape. Types: 0 Playing, 1 Streaming, 2 Listening, 3 Watching, 4 Custom, 5 Competing. */
export interface Activity {
  type: number;
  name: string;
  details?: string;
  state?: string;
  url?: string;
  application_id?: string;
  timestamps?: { start?: number; end?: number };
  assets?: { large_image?: string; large_text?: string; small_image?: string; small_text?: string };
  party?: { id?: string; size?: [number, number] };
  buttons?: { label: string; url: string }[];
  sync_id?: string;
}

export interface Connection {
  type: string;
  id: string;
  name: string;
  url: string | null;
  verified: boolean;
  /** Only on your own connections. */
  connection_id?: string;
  visibility?: number;
  show_activity?: boolean;
}

export interface RegisteredGame {
  /** The executable's file name, e.g. "factorio.exe". */
  exe: string;
  name: string;
  /** False to stop showing it even when detected. */
  enabled: boolean;
}

export interface NativeInfo {
  platform: "windows" | "macos" | "linux" | "android" | "ios";
  version: string;
  desktop: boolean;
  overlay: boolean;
  overlay_hotkey: string;
  game_detection: boolean;
  rpc: boolean;
}

/** Things the app tells the page. */
export type NativeEvent =
  | { type: "activities"; activities: Activity[] }
  | { type: "running_games"; games: { exe: string; name: string | null }[] }
  | { type: "deep_link"; url: string }
  | { type: "overlay_visible"; visible: boolean }
  | { type: "overlay_state"; state: import("@/components/Activity").OverlayState }
  | { type: "overlay_action"; action: "mute" | "deafen" };

type Internals = { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };

function internals(): Internals | null {
  if (typeof window === "undefined") return null;
  return ((window as unknown as { __TAURI_INTERNALS__?: Internals }).__TAURI_INTERNALS__ ?? null);
}

export const isNative = () => internals() !== null;

/** Call a command in the app. Rejects in a browser. */
export function invokeNative<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const i = internals();
  if (!i) return Promise.reject(new Error("Not running in the Phoenix app"));
  return i.invoke(cmd, args) as Promise<T>;
}

let infoCache: Promise<NativeInfo | null> | null = null;
export function nativeInfo(): Promise<NativeInfo | null> {
  if (!isNative()) return Promise.resolve(null);
  infoCache ??= invokeNative<NativeInfo>("native_info").catch(() => null);
  return infoCache;
}

/** Listen for events from the app. Returns an unsubscribe function. */
export function onNative(fn: (e: NativeEvent) => void): () => void {
  if (typeof window === "undefined") return () => {};
  const handler = (e: Event) => fn((e as CustomEvent<NativeEvent>).detail);
  window.addEventListener("phoenix-native", handler);
  return () => window.removeEventListener("phoenix-native", handler);
}

/** Open a link in the system browser when in the app, or a new tab otherwise. */
export function openExternal(url: string) {
  if (isNative()) invokeNative("open_external", { url }).catch(() => window.open(url, "_blank", "noopener"));
  else window.open(url, "_blank", "noopener");
}

/** The unread badge on the app icon (taskbar, dock, launcher). */
export function setBadge(count: number) {
  if (isNative()) invokeNative("set_badge", { count }).catch(() => {});
}

/** A system notification from the app (the browser Notification API works in a browser). */
export function nativeNotify(title: string, body: string) {
  return invokeNative("notify", { title, body });
}

/** "Playing", "Listening to"... for an activity type, as a translation key. */
export function activityVerbKey(type: number) {
  return ["playing", "streaming", "listening", "watching", "custom", "competing"][type] ?? "playing";
}
