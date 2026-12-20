"use client";

import { useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { displayName, type Channel, type Relationship } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { NavButton } from "./HeaderControls";

type Tab = "online" | "all" | "pending" | "blocked" | "add";

export function FriendsView() {
  const { state, setView } = useApp();
  const { t } = useT();
  const [tab, setTab] = useState<Tab>("online");
  const rels = Object.values(state.relationships);
  const status = (r: Relationship) => state.presences[r.id] ?? "offline";
  const list = rels.filter((r) => {
    if (tab === "online") return r.type === 1 && status(r) !== "offline";
    if (tab === "all") return r.type === 1;
    if (tab === "pending") return r.type === 3 || r.type === 4;
    if (tab === "blocked") return r.type === 2;
    return false;
  });
  const pendingCount = rels.filter((r) => r.type === 3).length;

  const openDm = async (userId: string) => {
    const c = await api<Channel>("POST", "/users/@me/channels", { recipient_ids: [userId] });
    setView({ kind: "home", dmId: c.id });
  };

  return (
    <section className="chat friends" aria-label={t("common.friends.title")}>
      <header className="chat-header">
        <NavButton />
        <h1>{t("common.friends.title")}</h1>
        <div role="tablist" className="tabs">
          {(["online", "all", "pending", "blocked", "add"] as Tab[]).map((k) => (
            <button
              key={k}
              role="tab"
              aria-selected={tab === k}
              className={`${tab === k ? "active" : ""} ${k === "add" ? "primary" : ""}`}
              onClick={() => setTab(k)}
            >
              {t(`common.friends.${k}`)}
              {k === "pending" && pendingCount > 0 && <span className="count">{pendingCount}</span>}
            </button>
          ))}
        </div>
      </header>
      {tab === "add" ? (
        <AddFriend />
      ) : (
        <ul className="friend-list" aria-label={t(`common.friends.${tab}`)}>
          {list.length === 0 && <li className="muted empty">{t("common.friends.empty")}</li>}
          {list.map((r) => (
            <li key={r.id} className="friend">
              <Avatar user={r.user} size={36} status={r.type === 1 ? status(r) : undefined} />
              <div className="friend-name">
                <strong>{r.nickname || displayName(r.user)}</strong>
                <span className="muted">
                  {r.type === 3
                    ? t("common.friends.incoming")
                    : r.type === 4
                      ? t("common.friends.outgoing")
                      : r.type === 1
                        ? t(`common.status.${status(r)}`)
                        : r.user.username}
                </span>
              </div>
              <div className="row">
                {r.type === 1 && <button onClick={() => openDm(r.id)}>{t("common.friends.message")}</button>}
                {r.type === 3 && (
                  <button className="primary" onClick={() => api("PUT", `/users/@me/relationships/${r.id}`, { type: 1 })}>
                    {t("common.friends.accept")}
                  </button>
                )}
                <button className="danger" onClick={() => api("DELETE", `/users/@me/relationships/${r.id}`)}>
                  {r.type === 2
                    ? t("common.friends.unblock")
                    : r.type === 1
                      ? t("common.friends.remove")
                      : t("common.friends.decline")}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function AddFriend() {
  const { t } = useT();
  const [name, setName] = useState("");
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api("POST", "/users/@me/relationships", { username: name });
      setMsg({ ok: true, text: t("common.friends.request_sent", { name }) });
      setName("");
    } catch (err) {
      setMsg({ ok: false, text: err instanceof ApiError ? err.message : String(err) });
    }
  };
  return (
    <form onSubmit={submit} className="add-friend stack">
      <p className="muted">{t("common.friends.add_hint")}</p>
      <div className="row">
        <input value={name} onChange={(e) => setName(e.target.value)} placeholder="username" aria-label={t("common.auth.username")} required />
        <button className="primary" type="submit">
          {t("common.friends.send_request")}
        </button>
      </div>
      {msg && (
        <p className={msg.ok ? "success" : "error"} role="status">
          {msg.text}
        </p>
      )}
    </form>
  );
}
