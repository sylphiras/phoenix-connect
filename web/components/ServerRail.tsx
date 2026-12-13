"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { ServerIcon } from "./Avatar";
import { Modal } from "./Modal";

export function ServerRail() {
  const { state, view, setView } = useApp();
  const { t } = useT();
  const [adding, setAdding] = useState(false);

  return (
    <nav className="server-rail" aria-label={t("common.nav.servers")}>
      <button
        className={`rail-item home ${view.kind === "home" ? "active" : ""}`}
        onClick={() => setView({ kind: "home" })}
        aria-label={t("common.nav.home")}
        aria-current={view.kind === "home" ? "page" : undefined}
        title={t("common.nav.home")}
      >
        <span aria-hidden="true">🔥</span>
      </button>
      <div className="rail-sep" />
      <ul>
        {state.serverOrder.map((id) => {
          const s = state.servers[id];
          if (!s) return null;
          const active = view.kind === "server" && view.serverId === id;
          return (
            <li key={id}>
              <button
                className={`rail-item ${active ? "active" : ""}`}
                onClick={() => setView({ kind: "server", serverId: id })}
                aria-label={s.name}
                aria-current={active ? "page" : undefined}
                title={s.name}
              >
                <ServerIcon name={s.name} icon={s.icon_url} />
              </button>
            </li>
          );
        })}
      </ul>
      <button
        className={`rail-item discover ${view.kind === "discover" ? "active" : ""}`}
        onClick={() => setView({ kind: "discover" })}
        aria-label={t("common.discover.title")}
        aria-current={view.kind === "discover" ? "page" : undefined}
        title={t("common.discover.title")}
      >
        <span aria-hidden="true">🧭</span>
      </button>
      <button className="rail-item add" onClick={() => setAdding(true)} aria-label={t("common.nav.add_server")} title={t("common.nav.add_server")}>
        <span aria-hidden="true">+</span>
      </button>
      {adding && <AddServer onClose={() => setAdding(false)} />}
    </nav>
  );
}

function AddServer({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const { setView } = useApp();
  const router = useRouter();
  const [name, setName] = useState("");
  const [invite, setInvite] = useState("");
  const [error, setError] = useState("");

  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    try {
      const s = await api<Server>("POST", "/servers", { name });
      setView({ kind: "server", serverId: s.id });
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    }
  };

  const join = (e: React.FormEvent) => {
    e.preventDefault();
    const code = invite.trim().split("/").filter(Boolean).pop();
    if (code) router.push(`/invite/${encodeURIComponent(code)}`);
  };

  return (
    <Modal title={t("common.server.create_title")} onClose={onClose}>
      <p className="muted">{t("common.server.create_hint")}</p>
      <form onSubmit={create} className="stack">
        <label>
          {t("common.server.name")}
          <input value={name} onChange={(e) => setName(e.target.value)} required minLength={2} maxLength={100} autoFocus />
        </label>
        <button className="primary" type="submit">
          {t("common.server.create")}
        </button>
      </form>
      <hr />
      <h3>{t("common.server.join_title")}</h3>
      <form onSubmit={join} className="row">
        <input
          value={invite}
          onChange={(e) => setInvite(e.target.value)}
          placeholder="https://chat.example.com/invite/AbCd2345"
          aria-label={t("common.server.join_hint")}
        />
        <button type="submit">{t("common.server.join")}</button>
      </form>
      {error && <p className="error" role="alert">{error}</p>}
    </Modal>
  );
}
