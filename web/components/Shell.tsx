"use client";

import { useT } from "@/lib/i18n";
import { ChannelType } from "@/lib/types";
import { AppProvider, useApp } from "./AppContext";
import { ChatView } from "./ChatView";
import { FriendsView } from "./FriendsView";
import { MemberList } from "./MemberList";
import { ServerRail } from "./ServerRail";
import { Sidebar } from "./Sidebar";

export function Shell() {
  return (
    <AppProvider>
      <Layout />
    </AppProvider>
  );
}

function Layout() {
  const { state, view, connection } = useApp();
  const { t } = useT();

  if (!state.me) {
    return (
      <main className="splash" aria-busy="true">
        <span className="splash-logo" aria-hidden="true">🔥</span>
        <p>{t(connection === "reconnecting" ? "common.connection.reconnecting" : "common.connection.connecting")}</p>
      </main>
    );
  }

  let main: React.ReactNode = null;
  let members: React.ReactNode = null;
  if (view.kind === "home") {
    const dm = view.dmId ? state.dms[view.dmId] : undefined;
    main = dm ? <ChatView channel={dm} /> : <FriendsView />;
  } else {
    const server = state.servers[view.serverId];
    if (server) {
      const channel =
        server.channels.find((c) => c.id === view.channelId) ??
        server.channels.find((c) => c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT);
      main = channel ? <ChatView channel={channel} /> : <section className="chat" />;
      members = <MemberList server={server} />;
    }
  }

  return (
    <div className="app">
      <a href="#main" className="skip-link">
        Skip to messages
      </a>
      {connection === "reconnecting" && (
        <div className="banner" role="status">
          {t("common.connection.reconnecting")}
        </div>
      )}
      <ServerRail />
      <Sidebar />
      <main id="main" className="main">
        {main}
      </main>
      {members}
    </div>
  );
}
