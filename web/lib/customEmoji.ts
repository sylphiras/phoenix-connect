import type { State } from "./store";
import type { CustomEmoji, Server } from "./types";

/** `<:name:id>` or `<a:name:id>` in message text. */
export const CUSTOM_EMOJI = /<a?:(\w{2,32}):(\d+)>/;

export const emojiUrl = (id: string) => `/api/v1/emojis/${id}`;

/** Custom emoji from every server you're in, the current one first. */
export function allCustomEmoji(state: State, first?: Server | null): { server: Server; emojis: CustomEmoji[] }[] {
  const out: { server: Server; emojis: CustomEmoji[] }[] = [];
  const servers = Object.values(state.servers);
  if (first) servers.sort((a, b) => (a.id === first.id ? -1 : b.id === first.id ? 1 : 0));
  for (const s of servers) if (s.emojis?.length) out.push({ server: s, emojis: s.emojis });
  return out;
}

export function findCustomByName(state: State, name: string, first?: Server | null): CustomEmoji | undefined {
  for (const { emojis } of allCustomEmoji(state, first)) {
    const e = emojis.find((x) => x.name === name);
    if (e) return e;
  }
  return undefined;
}

export const emojiToken = (e: CustomEmoji) => `<${e.animated ? "a" : ""}:${e.name}:${e.id}>`;

/** Reactions store custom emoji as `name:id`. */
export function reactionKey(picked: string): string {
  const m = CUSTOM_EMOJI.exec(picked);
  return m ? `${m[1]}:${m[2]}` : picked;
}

export function parseReaction(emoji: string): { name: string; id: string } | null {
  const m = /^(\w{2,32}):(\d+)$/.exec(emoji);
  return m ? { name: m[1], id: m[2] } : null;
}
