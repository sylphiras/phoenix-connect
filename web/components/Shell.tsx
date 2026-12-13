"use client";

import { useT } from "@/lib/i18n";
import { VoiceProvider } from "@/lib/voice";
import { ChannelType } from "@/lib/types";
import { AppProvider, useApp } from "./AppContext";
import { ChatView } from "./ChatView";
import { CommunityGate, DiscoverView } from "./Community";
import { EventReminder } from "./Events";
import { FriendsView } from "./FriendsView";
import { MemberList } from "./MemberList";
import { ServerRail } from "./ServerRail";
import { Sidebar } from "./Sidebar";
import { ForumView, ThreadPanel } from "./Threads";
import { VoiceView } from "./Voice";

export function Shell() {
  return (
    <AppProvider>
      <VoiceProvider>
        <Layout />
      </VoiceProvider>
    </AppProvider>
  );
}

function Layout() {
  const { state, view, setView, connection } = useApp();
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
  let gate: React.ReactNode = null;
  if (view.kind === "discover") {
    main = <DiscoverView />;
  } else if (view.kind === "home") {
    const dm = view.dmId ? state.dms[view.dmId] : undefined;
    main = dm ? <ChatView channel={dm} /> : <FriendsView />;
  } else {
    const server = state.servers[view.serverId];
    if (server) {
      const channel =
        server.channels.find((c) => c.id === view.channelId) ??
        server.channels.find((c) => c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT);
      main = !channel ? (
        <section className="chat" />
      ) : channel.type === ChannelType.VOICE || channel.type === ChannelType.STAGE ? (
        <section className="chat" aria-label={channel.name ?? ""}>
          <header className="chat-header">
            <h1>
              <span aria-hidden="true" className="muted">{channel.type === ChannelType.STAGE ? "📡" : "🔊"}</span> {channel.name}
            </h1>
          </header>
          <VoiceView channel={channel} title={channel.name ?? ""} />
        </section>
      ) : channel.type === ChannelType.FORUM || channel.type === ChannelType.MEDIA ? (
        <ForumView key={channel.id} server={server} channel={channel} />
      ) : (
        <ChatView channel={channel} />
      );
      gate = <CommunityGate key={server.id} server={server} />;
      members = view.threadId ? (
        <ThreadPanel
          key={view.threadId}
          server={server}
          threadId={view.threadId}
          onClose={() => setView({ kind: "server", serverId: server.id, channelId: channel?.id })}
        />
      ) : (
        <MemberList server={server} />
      );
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
      {gate}
      <EventReminder />
    </div>
  );
}
