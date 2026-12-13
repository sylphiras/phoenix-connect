export interface EmojiItem {
  emoji: string;
  name: string;
  slug: string;
  skin_tone_support: boolean;
}
export interface EmojiGroup {
  name: string;
  slug: string;
  emojis: EmojiItem[];
}

const RECENT_KEY = "phoenix_recent_emoji";
const TONE_KEY = "phoenix_skin_tone";
export const TONES = ["", "\u{1F3FB}", "\u{1F3FC}", "\u{1F3FD}", "\u{1F3FE}", "\u{1F3FF}"];

let cache: Promise<EmojiGroup[]> | null = null;

/** The full emoji list, loaded on first use so it isn't in the main bundle. */
export function loadEmoji(): Promise<EmojiGroup[]> {
  cache ??= import("unicode-emoji-json/data-by-group.json").then((m) => {
    const groups = (m.default ?? m) as unknown as { name: string; slug: string; emojis: (EmojiItem & { emoji_version: string })[] }[];
    // Very new emoji show as boxes on many systems, so leave them out.
    return groups
      .filter((g) => g.slug !== "component")
      .map((g) => ({ ...g, emojis: g.emojis.filter((e) => parseFloat(e.emoji_version) <= 15) }));
  });
  return cache;
}

export function withTone(e: EmojiItem, tone: number): string {
  if (!tone || !e.skin_tone_support) return e.emoji;
  // Put the tone after the first code point (before any joiners or variation selectors).
  const chars = Array.from(e.emoji);
  const base = chars[0];
  const rest = chars.slice(1).filter((c) => c !== "️");
  return base + TONES[tone] + rest.join("");
}

export function getTone(): number {
  if (typeof localStorage === "undefined") return 0;
  return Number(localStorage.getItem(TONE_KEY) ?? 0) || 0;
}
export function setTone(n: number) {
  localStorage.setItem(TONE_KEY, String(n));
}

export function recentEmoji(): string[] {
  if (typeof localStorage === "undefined") return [];
  try {
    return JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
  } catch {
    return [];
  }
}
export function rememberEmoji(e: string) {
  const list = [e, ...recentEmoji().filter((x) => x !== e)].slice(0, 24);
  localStorage.setItem(RECENT_KEY, JSON.stringify(list));
}
