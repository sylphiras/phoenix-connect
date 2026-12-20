"use client";

import { NativeBridge } from "./Activity";
import { CheckoutReturnNotice } from "./Billing";
import { useEffect, useRef } from "react";
import { useT } from "@/lib/i18n";
import { isPhone, UiProvider, useUi } from "@/lib/ui";
import { VoiceProvider } from "@/lib/voice";
import { ChannelType } from "@/lib/types";
import { AppProvider, useApp } from "./AppContext";
import { ChatView } from "./ChatView";
import { MembersToggle, NavButton } from "./HeaderControls";
import { CommunityGate, DiscoverView } from "./Community";
import { Effects } from "./Effects";
import { E2eeEffects } from "./Privacy";
import { NestMembers, NestView } from "./Nests";
import { SoundboardEffects } from "./Expressions";
import { ShortcutsModal } from "./Shortcuts";
import { Tooltips } from "./Tooltips";
import { EventReminder } from "./Events";
import { FriendsView } from "./FriendsView";
import { MemberList } from "./MemberList";
import { MobileTabs } from "./MobileTabs";
import { ProfileProvider } from "./Profile";
import { ServerRail } from "./ServerRail";
import { UserSettings } from "./Settings";
import { SearchPanel } from "./Search";
import { QuickSwitcher } from "./QuickSwitcher";
import { Sidebar } from "./Sidebar";
import { ForumView, ThreadPanel } from "./Threads";
import { VoiceView } from "./Voice";
import { Radio, Volume2 } from "lucide-react";
import { Logo } from "./Logo";

export function Shell() {
  return (
    <AppProvider>
      <VoiceProvider>
        <UiProvider>
          <ProfileProvider>
            <Layout />
          </ProfileProvider>
        </UiProvider>
      </VoiceProvider>
    </AppProvider>
  );
}

function Layout() {
  const { state, view, setView, connection } = useApp();
  const { t } = useT();
  const ui = useUi();
  const viewKey = JSON.stringify(view);
  const threadId = view.kind === "server" ? view.threadId : undefined;
  // On phones, picking a channel closes the drawer, and opening a thread slides it in.
  useEffect(() => {
    // Choosing a server or Home keeps the drawer open so you can pick a channel or DM next.
    const picked = view.kind === "discover" || (view.kind === "home" && !!view.dmId) || (view.kind === "server" && !!view.channelId);
    if (picked) ui.setNavOpen(false);
    if (!threadId) ui.setSideOpen(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewKey]);
  useEffect(() => {
    if (threadId && isPhone()) ui.setSideOpen(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [threadId]);
  // Swipe right for channels, left for members, like the phone apps people know.
  const touch = useRef<{ x: number; y: number } | null>(null);
  const onTouchStart = (e: React.TouchEvent) => {
    const p = e.touches[0];
    touch.current = { x: p.clientX, y: p.clientY };
  };
  const onTouchEnd = (e: React.TouchEvent) => {
    const start = touch.current;
    touch.current = null;
    if (!start || !isPhone()) return;
    const p = e.changedTouches[0];
    const dx = p.clientX - start.x;
    const dy = p.clientY - start.y;
    if (Math.abs(dx) < 60 || Math.abs(dy) > Math.abs(dx) * 0.6) return;
    if (dx > 0) {
      if (ui.sideOpen) ui.setSideOpen(false);
      else ui.setNavOpen(true);
    } else if (ui.navOpen) ui.setNavOpen(false);
    else if (view.kind === "server") ui.setSideOpen(true);
  };

  if (!state.me) {
    return (
      <main className="splash" aria-busy="true">
        <span className="splash-logo" aria-hidden="true"><Logo size={64} /></span>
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
  } else if (view.kind === "nest") {
    const nest = state.nests[view.nestId];
    if (nest) {
      main = <NestView key={nest.id} nest={nest} tab={view.tab ?? "chat"} />;
      members = <NestMembers nest={nest} />;
    }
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
            <NavButton />
            <h1>
              <span aria-hidden="true" className="muted">{channel.type === ChannelType.STAGE ? <Radio /> : <Volume2 />}</span> {channel.name}
            </h1>
            <MembersToggle />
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
          onClose={() => {
            ui.setSideOpen(false);
            setView({ kind: "server", serverId: server.id, channelId: channel?.id });
          }}
        />
      ) : (
        <MemberList server={server} />
      );
    }
  }

  if (ui.search && view.kind !== "discover") members = <SearchPanel key={JSON.stringify(ui.search)} search={ui.search} />;

  return (
    <div
      className={`app ${ui.navOpen ? "nav-open" : ""} ${ui.sideOpen ? "side-open" : ""} ${members && !threadId && !ui.search && !ui.showMembers ? "hide-members" : ""} ${members ? "" : "no-side"}`}
      onTouchStart={onTouchStart}
      onTouchEnd={onTouchEnd}
    >
      <a href="#main" className="skip-link">
        Skip to messages
      </a>
      {connection === "reconnecting" && (
        <div className="banner" role="status">
          {t("common.connection.reconnecting")}
        </div>
      )}
      <div className="nav-panel">
        <div className="nav-columns">
          <ServerRail />
          <Sidebar />
        </div>
        <MobileTabs />
      </div>
      <main id="main" className="main">
        {main}
      </main>
      {members && <div className="side-panel">{members}</div>}
      <div
        className="scrim"
        aria-hidden="true"
        onClick={() => {
          ui.setNavOpen(false);
          ui.setSideOpen(false);
        }}
      />
      {gate}
      <EventReminder />
      <Effects />
      <E2eeEffects />
      <CheckoutReturnNotice />
      <SoundboardEffects />
      <ShortcutsModal />
      <Tooltips />
      <NativeBridge />
      {ui.settings && <UserSettings />}
      {ui.switcher && <QuickSwitcher onClose={() => ui.setSwitcher(false)} />}
    </div>
  );
}
