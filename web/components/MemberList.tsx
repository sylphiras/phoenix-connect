"use client";

import { useEffect, useMemo } from "react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { displayName, timedOut, type Member, type Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { nameplateClass, nameplateStyle } from "./Cosmetics";
import { useProfile } from "./Profile";
import { ActivityLine } from "./Activity";
import { Crown, Hourglass } from "lucide-react";

export function MemberList({ server }: { server: Server }) {
  const { state, dispatch } = useApp();
  const { t } = useT();
  const members = state.members[server.id];
  const { openProfile } = useProfile();

  useEffect(() => {
    api<Member[]>("GET", `/servers/${server.id}/members?limit=1000`)
      .then((m) => dispatch({ type: "members", serverId: server.id, members: m }))
      .catch(() => {});
  }, [server.id, dispatch]);

  const groups = useMemo(() => {
    if (!members) return [];
    const status = (m: Member) => (m.user.id === state.me?.id ? "online" : state.presences[m.user.id] ?? "offline");
    const hoisted = server.roles.filter((r) => r.hoist).sort((a, b) => b.position - a.position);
    const used = new Set<string>();
    const out: { label: string; color?: number; items: Member[] }[] = [];
    for (const role of hoisted) {
      const items = members.filter((m) => status(m) !== "offline" && !used.has(m.user.id) && m.roles.includes(role.id));
      items.forEach((m) => used.add(m.user.id));
      if (items.length) out.push({ label: role.name, color: role.color, items });
    }
    const online = members.filter((m) => status(m) !== "offline" && !used.has(m.user.id));
    const offline = members.filter((m) => status(m) === "offline");
    if (online.length) out.push({ label: t("common.status.online"), items: online });
    if (offline.length) out.push({ label: t("common.status.offline"), items: offline });
    return out.map((g) => ({ ...g, status }));
  }, [members, server.roles, state.presences, state.me?.id, t]);

  const roleColor = (m: Member) => {
    const top = server.roles.filter((r) => m.roles.includes(r.id) && r.color).sort((a, b) => b.position - a.position)[0];
    return top ? `#${top.color.toString(16).padStart(6, "0")}` : undefined;
  };

  return (
    <aside className="member-list" aria-label={t("common.server.members", { count: members?.length ?? 0 })}>
      {groups.map((g) => (
        <section key={g.label}>
          <h3 className="category">
            {g.label} — {g.items.length}
          </h3>
          <ul>
            {g.items.map((m) => (
              <li key={m.user.id} className={`member ${g.status(m) === "offline" ? "offline" : ""} ${nameplateClass(m.user)}`} style={nameplateStyle(m.user)}>
                <button className="member-button" onClick={(e) => openProfile(m.user, { x: e.currentTarget.getBoundingClientRect().left - 316, y: e.currentTarget.getBoundingClientRect().top }, server)}>
                <Avatar user={m.user} size={32} status={g.status(m)} />
                <span className="member-names">
                  <span className="truncate" style={{ color: roleColor(m) }}>
                    {m.nickname || displayName(m.user)}
                  </span>
                  {g.status(m) !== "offline" && <ActivityLine userId={m.user.id} />}
                </span>
                {timedOut(m) && (
                  <span title={t("common.mod.timeout")} aria-label={t("common.mod.timeout")}>
                    <Hourglass />
                  </span>
                )}
                {server.owner_id === m.user.id && (
                  <span title="Server owner" aria-label="Server owner">
                    <Crown className="owner-crown" />
                  </span>
                )}
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </aside>
  );
}
