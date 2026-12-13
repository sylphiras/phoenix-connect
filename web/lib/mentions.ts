import { emojiToken, findCustomByName } from "./customEmoji";
import type { State } from "./store";
import type { Channel, Server, User } from "./types";

/** Find a user we already know about (members, DMs, friends, message authors). */
export function findUser(state: State, id: string): User | undefined {
  if (state.me?.id === id) return state.me;
  for (const list of Object.values(state.members)) {
    const m = list.find((x) => x.user.id === id);
    if (m) return m.user;
  }
  for (const c of Object.values(state.dms)) {
    const u = c.recipients?.find((x) => x.id === id);
    if (u) return u;
  }
  const r = state.relationships[id];
  if (r) return r.user;
  for (const list of Object.values(state.messages)) {
    const m = list.find((x) => x.author?.id === id);
    if (m?.author) return m.author;
  }
  return undefined;
}

export function findChannel(state: State, id: string): { channel: Channel; server?: Server } | undefined {
  for (const s of Object.values(state.servers)) {
    const c = s.channels.find((x) => x.id === id) ?? s.threads?.find((x) => x.id === id);
    if (c) return { channel: c, server: s };
  }
  const dm = state.dms[id];
  return dm ? { channel: dm } : undefined;
}

/** Turn stored tokens back into text you can edit: <@id> → @username, <#id> → #channel. */
export function fromTokens(text: string, state: State, server?: Server | null): string {
  return text
    .replace(/<@!?(\d+)>/g, (all, id) => {
      const u = findUser(state, id);
      return u ? `@${u.username}` : all;
    })
    .replace(/<@&(\d+)>/g, (all, id) => {
      const r = server?.roles.find((x) => x.id === id);
      return r && !/\s/.test(r.name) ? `@${r.name}` : all;
    })
    .replace(/<#(\d+)>/g, (all, id) => {
      const c = server?.channels.find((x) => x.id === id);
      return c?.name && !/\s/.test(c.name) ? `#${c.name}` : all;
    })
    .replace(/<a?:(\w{2,32}):(\d+)>/g, (all, name: string, id: string) => (findCustomByName(state, name, server)?.id === id ? `:${name}:` : all));
}

/**
 * Turn what you typed into tokens before sending: @username → <@id>, @role → <@&id>, #channel → <#id>.
 * `picked` holds labels chosen from autocomplete (which may contain spaces), mapped to their tokens.
 */
export function toTokens(text: string, state: State, server: Server | null | undefined, people: User[], picked: Map<string, string>): string {
  // Leave code spans and blocks alone.
  return text
    .split(/(```[\s\S]*?```|`[^`\n]+`)/g)
    .map((part, i) => {
      if (i % 2 === 1) return part;
      let out = part;
      for (const [label, token] of [...picked.entries()].sort((a, b) => b[0].length - a[0].length)) {
        out = out.split(label).join(token);
      }
      out = out.replace(/(^|[^\w<])@([\w.]{2,32})/g, (all, pre, name: string) => {
        const lower = name.toLowerCase();
        if (lower === "everyone" || lower === "here") return all;
        const u = people.find((p) => p.username.toLowerCase() === lower);
        if (u) return `${pre}<@${u.id}>`;
        const r = server?.roles.find((x) => x.name.toLowerCase() === lower && x.id !== server.id);
        return r ? `${pre}<@&${r.id}>` : all;
      });
      if (server) {
        out = out.replace(/(^|[^\w<])#([\w-]{1,100})/g, (all, pre, name: string) => {
          const c = server.channels.find((x) => x.name?.toLowerCase() === name.toLowerCase() && x.type !== 4);
          return c ? `${pre}<#${c.id}>` : all;
        });
      }
      out = out.replace(/(^|[^\w<]):(\w{2,32}):/g, (all, pre, name: string) => {
        const e = findCustomByName(state, name, server);
        return e ? `${pre}${emojiToken(e)}` : all;
      });
      return out;
    })
    .join("");
}
