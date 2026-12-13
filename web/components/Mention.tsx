"use client";

import { findChannel, findUser } from "@/lib/mentions";
import { hexColor } from "@/lib/settings";
import { displayName } from "@/lib/types";
import { useApp } from "./AppContext";
import { useProfile } from "./Profile";

export function UserMention({ id }: { id: string }) {
  const { state, view } = useApp();
  const { openProfile } = useProfile();
  const u = findUser(state, id);
  if (!u) return <span className="mention">@{"unknown-user"}</span>;
  const server = view.kind === "server" ? state.servers[view.serverId] : undefined;
  const member = server ? state.members[server.id]?.find((m) => m.user.id === id) : undefined;
  return (
    <button className="mention" onClick={(e) => openProfile(u, e, server)}>
      @{member?.nickname || displayName(u)}
    </button>
  );
}

export function RoleMention({ id }: { id: string }) {
  const { state } = useApp();
  for (const s of Object.values(state.servers)) {
    const r = s.roles.find((x) => x.id === id);
    if (r) {
      const color = hexColor(r.color || null);
      return (
        <span className="mention role" style={color ? ({ "--mention": color } as React.CSSProperties) : undefined}>
          @{r.name}
        </span>
      );
    }
  }
  return <span className="mention">@deleted-role</span>;
}

export function ChannelMention({ id }: { id: string }) {
  const { state, setView } = useApp();
  const found = findChannel(state, id);
  if (!found?.server) return <span className="mention">#unknown</span>;
  const { channel, server } = found;
  return (
    <button
      className="mention"
      onClick={() =>
        channel.type === 11 || channel.type === 12
          ? setView({ kind: "server", serverId: server.id, channelId: channel.parent_id ?? undefined, threadId: channel.id })
          : setView({ kind: "server", serverId: server.id, channelId: channel.id })
      }
    >
      #{channel.name}
    </button>
  );
}
