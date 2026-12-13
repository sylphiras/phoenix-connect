import { api, ApiError } from "./api";
import type { Channel, Server } from "./types";

/** Built-in slash commands. Names match locale keys (common.commands.*). */
export interface SlashCommand {
  name: string;
  /** Only in servers. */
  server?: boolean;
}

export const COMMANDS: SlashCommand[] = [
  { name: "shrug" },
  { name: "tableflip" },
  { name: "unflip" },
  { name: "me" },
  { name: "spoiler" },
  { name: "poll" },
  { name: "nick", server: true },
  { name: "timestamp" },
];

export function matchCommands(query: string, inServer: boolean): SlashCommand[] {
  const q = query.toLowerCase();
  return COMMANDS.filter((c) => (inServer || !c.server) && c.name.startsWith(q));
}

export interface CommandResult {
  /** What to send instead of the typed text. */
  content?: string;
  /** The command did its job; send nothing. */
  handled?: boolean;
  /** A locale key to show as an error. */
  error?: string;
  vars?: Record<string, string | number>;
}

const add = (text: string, face: string) => (text.trim() ? `${text.trim()} ${face}` : face);

/** Run a command typed in the composer. Unknown commands are sent as plain text, like Discord. */
export async function runCommand(
  name: string,
  args: string,
  ctx: { channel: Channel; server: Server | null; openPoll: () => void },
): Promise<CommandResult> {
  switch (name) {
    case "shrug":
      return { content: add(args, "¯\\_(ツ)_/¯") };
    case "tableflip":
      return { content: add(args, "(╯°□°)╯︵ ┻━┻") };
    case "unflip":
      return { content: add(args, "┬─┬ノ( º _ ºノ)") };
    case "me":
      return args.trim() ? { content: `*${args.trim()}*` } : { error: "common.commands.needs_text" };
    case "spoiler":
      return args.trim() ? { content: `||${args.trim()}||` } : { error: "common.commands.needs_text" };
    case "poll":
      ctx.openPoll();
      return { handled: true };
    case "timestamp": {
      // "/timestamp" posts the current time; "/timestamp 2026-12-31 20:00" posts that time.
      const when = args.trim() ? new Date(args.trim()) : new Date();
      if (Number.isNaN(when.getTime())) return { error: "common.commands.bad_time" };
      return { content: `<t:${Math.floor(when.getTime() / 1000)}:F> (<t:${Math.floor(when.getTime() / 1000)}:R>)` };
    }
    case "nick": {
      if (!ctx.server) return { error: "common.commands.server_only" };
      try {
        await api("PATCH", `/servers/${ctx.server.id}/members/@me`, { nickname: args.trim() });
        return { handled: true };
      } catch (e) {
        return { error: "common.commands.failed", vars: { reason: e instanceof ApiError ? e.message : String(e) } };
      }
    }
    default:
      return {};
  }
}
