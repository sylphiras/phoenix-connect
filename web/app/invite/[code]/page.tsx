"use client";

import { use, useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import { api, ApiError, getToken } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { Server } from "@/lib/types";
import { ServerIcon } from "@/components/Avatar";

interface InvitePreview {
  code: string;
  server: Server;
  member_count: number;
  online_count: number;
}

export default function InvitePage({ params }: { params: Promise<{ code: string }> }) {
  const { code } = use(params);
  const { t } = useT();
  const router = useRouter();
  const [invite, setInvite] = useState<InvitePreview | null>(null);
  const [error, setError] = useState("");
  const [loggedIn, setLoggedIn] = useState(false);

  useEffect(() => {
    setLoggedIn(!!getToken());
    api<InvitePreview>("GET", `/invites/${encodeURIComponent(code)}`)
      .then(setInvite)
      .catch(() => setError(t("common.invite.invalid")));
  }, [code, t]);

  const accept = async () => {
    if (!getToken()) {
      router.push(`/login?next=${encodeURIComponent(`/invite/${code}`)}`);
      return;
    }
    try {
      const s = await api<Server>("POST", `/invites/${encodeURIComponent(code)}`);
      localStorage.setItem("phoenix_view", JSON.stringify({ kind: "server", serverId: s.id }));
      router.push("/app");
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };

  return (
    <main className="auth">
      <div className="auth-card stack invite-card">
        {invite ? (
          <>
            <p className="muted">{t("common.invite.title")}</p>
            <div className="invite-icon">
              <ServerIcon name={invite.server.name} icon={invite.server.icon_url} size={72} />
            </div>
            <h1>{invite.server.name}</h1>
            <p className="muted">
              <span className="presence-dot online" /> {t("common.invite.online", { count: invite.online_count })} ·{" "}
              {t("common.invite.members", { count: invite.member_count })}
            </p>
            <button className="primary" onClick={accept}>
              {loggedIn ? t("common.invite.accept") : t("common.invite.login_first")}
            </button>
          </>
        ) : (
          <p>{error || "…"}</p>
        )}
        {invite && error && <p className="error" role="alert">{error}</p>}
      </div>
    </main>
  );
}
