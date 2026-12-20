"use client";

import { ServerFlaresModal, ServerShopModal } from "./ServerPerks";
import { usePayments } from "@/lib/billing";
import { useEffect, useMemo, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, displayName, has, Perm, type Channel, type Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { VoiceBar, VoiceChannelMembers } from "./Voice";
import { ServerSettings } from "./Moderation";
import { ChannelSettings } from "./ServerAdmin";
import { SidebarThreads } from "./Threads";
import { EventsButton } from "./Events";
import { NicknameModal, ServerNotifyModal } from "./Notify";
import { channelPrefs } from "@/lib/notify";
import { useVoice } from "@/lib/voice";
import { THEMES, useUi } from "@/lib/ui";
import { useSettings } from "@/lib/settings";
import { isUnread, mentionCount } from "@/lib/store";
import { SidebarNests } from "./Nests";
import { SupportButton } from "./Creator";
import { Check, ChevronDown, Globe, Hash, HeadphoneOff, Headphones, LogOut, Megaphone, MessagesSquare, Mic, MicOff, Palette, Pencil, Radio, Settings, Users, Volume2 } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { Image as ImageIcon } from "lucide-react";

export function Sidebar() {
  const { view, state } = useApp();
  const nestServer = view.kind === "nest" ? state.nests[view.nestId]?.server_id : null;
  return (
    <aside className="sidebar">
      {view.kind === "server" ? <ServerSidebar serverId={view.serverId} /> : nestServer ? <ServerSidebar serverId={nestServer} /> : <HomeSidebar />}
      <VoiceBar />
      <UserBar />
    </aside>
  );
}

export function dmName(c: Channel, meId: string | undefined): string {
  if (c.name) return c.name;
  const others = (c.recipients ?? []).filter((u) => u.id !== meId);
  return others.map(displayName).join(", ") || "Just you";
}

function HomeSidebar() {
  const { state, view, setView } = useApp();
  const { setNavOpen: closeNav, setSwitcher } = useUi();
  const { t } = useT();
  const dms = useMemo(
    () =>
      Object.values(state.dms).sort((a, b) =>
        BigInt(b.last_message_id ?? b.id) > BigInt(a.last_message_id ?? a.id) ? 1 : -1,
      ),
    [state.dms],
  );
  const meId = state.me?.id;
  return (
    <>
      <header className="sidebar-header">
        <button className="find-button" onClick={() => setSwitcher(true)}>
          {t("common.switcher.find")}
        </button>
      </header>
      <nav className="channel-list" aria-label={t("common.nav.direct_messages")}>
        <button
          className={`channel ${view.kind === "home" && !view.dmId ? "active" : ""}`}
          onClick={() => {
            setView({ kind: "home" });
            closeNav(false);
          }}
        >
          <Users aria-hidden="true" /> {t("common.nav.friends")}
        </button>
        <h3 className="category">{t("common.nav.direct_messages")}</h3>
        <ul>
          {dms.map((c) => {
            const other = c.recipients?.find((u) => u.id !== meId);
            const active = view.kind === "home" && view.dmId === c.id;
            return (
              <li key={c.id}>
                <button
                  className={`channel dm ${active ? "active" : ""} ${!active && isUnread(state, c) ? "unread" : ""}`}
                  onClick={() => {
                    setView({ kind: "home", dmId: c.id });
                    closeNav(false);
                  }}
                  aria-current={active ? "page" : undefined}
                >
                  <Avatar user={other} size={28} status={other ? state.presences[other.id] ?? "offline" : undefined} />
                  <span className="truncate">{dmName(c, meId)}</span>
                  <MentionBadge count={mentionCount(state, c.id)} />
                </button>
              </li>
            );
          })}
        </ul>
        <SidebarNests />
      </nav>
    </>
  );
}

function ServerSidebar({ serverId }: { serverId: string }) {
  const { state, view, setView } = useApp();
  const { setNavOpen: closeNav } = useUi();
  const { t } = useT();
  const voiceCtx = useVoice();
  const server = state.servers[serverId];
  const [menu, setMenu] = useState(false);
  const [modal, setModal] = useState<"invite" | "channel" | "settings" | "notify" | "nick" | "flares" | "shop" | null>(null);
  const payments = usePayments();
  const [editing, setEditing] = useState<Channel | null>(null);
  const canManageChannels = !!server && has(server.permissions, Perm.MANAGE_CHANNELS);

  const groups = useMemo(() => {
    if (!server) return [];
    const cats = server.channels.filter((c) => c.type === ChannelType.CATEGORY);
    const loose = server.channels.filter((c) => c.type !== ChannelType.CATEGORY && !c.parent_id);
    return [
      { cat: null as Channel | null, items: loose },
      ...cats.map((cat) => ({ cat, items: server.channels.filter((c) => c.parent_id === cat.id) })),
    ];
  }, [server]);

  if (!server) return null;
  const perms = server.permissions;
  const isOwner = server.owner_id === state.me?.id;

  const leave = async () => {
    if (!confirm(`${t("common.server.leave")}: ${server.name}?`)) return;
    await api("DELETE", `/servers/${server.id}/members/@me`).catch(() => {});
    setView({ kind: "home" });
  };

  return (
    <>
      <header className="sidebar-header">
        <button className="server-menu-button" onClick={() => setMenu(!menu)} aria-expanded={menu} aria-haspopup="menu">
          <h2 className="truncate">{server.name}</h2>
          <ChevronDown aria-hidden="true" />
        </button>
        {menu && (
          <ul className="menu" role="menu" onClick={() => setMenu(false)}>
            {has(perms, Perm.CREATE_INVITE) && (
              <li role="none">
                <button role="menuitem" onClick={() => setModal("invite")}>
                  {t("common.server.invite_people")}
                </button>
              </li>
            )}
            {(has(perms, Perm.MANAGE_SERVER) || has(perms, Perm.MANAGE_ROLES) || has(perms, Perm.MANAGE_EXPRESSIONS) || has(perms, Perm.VIEW_AUDIT_LOG) || has(perms, Perm.BAN_MEMBERS)) && (
              <li role="none">
                <button role="menuitem" onClick={() => setModal("settings")}>
                  {t("common.settings.open")}
                </button>
              </li>
            )}
            {has(perms, Perm.MANAGE_CHANNELS) && (
              <li role="none">
                <button role="menuitem" onClick={() => setModal("channel")}>
                  {t("common.server.create_channel")}
                </button>
              </li>
            )}
            <li role="none">
              <button role="menuitem" onClick={() => api("POST", `/servers/${server.id}/ack`).catch(() => {})}>
                {t("common.notify.mark_read")}
              </button>
            </li>
            <li role="none">
              <button role="menuitem" onClick={() => setModal("flares")}>
                {t("billing.flares.server_title")}
              </button>
            </li>
            {payments?.enabled && (
              <li role="none">
                <button role="menuitem" onClick={() => setModal("shop")}>
                  {t("billing.store.open")}
                </button>
              </li>
            )}
            <li role="none">
              <button role="menuitem" onClick={() => setModal("notify")}>
                {t("common.notify.menu")}
              </button>
            </li>
            {has(perms, Perm.CHANGE_NICKNAME) && (
              <li role="none">
                <button role="menuitem" onClick={() => setModal("nick")}>
                  {t("common.notify.server_profile")}
                </button>
              </li>
            )}
            {!isOwner && (
              <li role="none">
                <button role="menuitem" className="danger" onClick={leave}>
                  {t("common.server.leave")}
                </button>
              </li>
            )}
          </ul>
        )}
      </header>
      <nav className="channel-list" aria-label={server.name}>
        <EventsButton server={server} />
        {server.creator_support && <SupportButton server={server} />}
        {groups.map(({ cat, items }) => (
          <div key={cat?.id ?? "loose"}>
            {cat && (
              <h3 className="category">
                <span className="truncate">{cat.name}</span>
                {canManageChannels && (
                  <button className="icon-button channel-gear" onClick={() => setEditing(cat)} aria-label={t("common.channel.edit", { name: cat.name ?? "" })} title={t("common.channel.edit", { name: cat.name ?? "" })}>
                    <Settings />
                  </button>
                )}
              </h3>
            )}
            <ul>
              {items.map((c) => {
                const active = view.kind === "server" && view.channelId === c.id;
                const voice = c.type === ChannelType.VOICE || c.type === ChannelType.STAGE;
                const pref = channelPrefs(state, c.id, serverId);
                return (
                  <li key={c.id}>
                    <button
                      className={`channel ${active ? "active" : ""} ${pref.muted ? "muted" : ""} ${!voice && !active && !pref.muted && isUnread(state, c) ? "unread" : ""}`}
                      onClick={() => {
                        setView({ kind: "server", serverId, channelId: c.id });
                        closeNav(false);
                        if (voice && state.voiceEnabled && voiceCtx.channelId !== c.id) voiceCtx.join(c.id);
                      }}
                      aria-current={active ? "page" : undefined}
                      title={voice ? (state.voiceEnabled ? t("common.voice.join") : t("common.voice.disabled")) : c.topic ?? undefined}
                    >
                      <span className="channel-icon" aria-hidden="true">
                        {(() => { const I = CHANNEL_ICONS[c.type] ?? Hash; return <I />; })()}
                      </span>
                      <span className="truncate">{c.name}</span>
                      <MentionBadge count={pref.level === "none" ? 0 : mentionCount(state, c.id)} />
                    </button>
                    {canManageChannels && (
                      <button className="icon-button channel-gear" onClick={() => setEditing(c)} aria-label={t("common.channel.edit", { name: c.name ?? "" })} title={t("common.channel.edit", { name: c.name ?? "" })}>
                        <Settings />
                      </button>
                    )}
                    {voice && <VoiceChannelMembers channelId={c.id} />}
                    <SidebarThreads server={server} channel={c} />
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
        <SidebarNests serverId={serverId} />
      </nav>
      {modal === "invite" && <InviteModal server={server} onClose={() => setModal(null)} />}
      {modal === "channel" && <CreateChannelModal server={server} onClose={() => setModal(null)} />}
      {modal === "settings" && <ServerSettings server={server} onClose={() => setModal(null)} />}
      {modal === "notify" && <ServerNotifyModal server={server} onClose={() => setModal(null)} />}
      {modal === "flares" && <ServerFlaresModal server={server} onClose={() => setModal(null)} />}
      {modal === "shop" && <ServerShopModal server={server} onClose={() => setModal(null)} />}
      {modal === "nick" && <NicknameModal server={server} onClose={() => setModal(null)} />}
      {editing && <ChannelSettings server={server} channel={server.channels.find((c) => c.id === editing.id) ?? editing} onClose={() => setEditing(null)} />}
    </>
  );
}

function InviteModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { view } = useApp();
  const [link, setLink] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const channel =
    (view.kind === "server" && server.channels.find((c) => c.id === view.channelId)) ||
    server.channels.find((c) => c.type === ChannelType.TEXT);

  const channelId = channel?.id;
  useEffect(() => {
    if (!channelId) return;
    let cancelled = false;
    api<{ code: string }>("POST", `/channels/${channelId}/invites`, {})
      .then((inv) => !cancelled && setLink(`${location.origin}/invite/${inv.code}`))
      .catch((e) => !cancelled && setError(e instanceof ApiError ? e.message : String(e)));
    return () => {
      cancelled = true;
    };
  }, [channelId]);

  return (
    <Modal title={t("common.server.invite_people")} onClose={onClose}>
      <p>{t("common.server.invite_copy")}</p>
      <div className="row">
        <input readOnly value={link ?? "…"} aria-label={t("common.server.invite_people")} onFocus={(e) => e.target.select()} />
        <button
          className="primary"
          disabled={!link}
          onClick={() => link && navigator.clipboard.writeText(link).then(() => setCopied(true))}
        >
          {copied ? t("common.server.copied") : t("common.server.copy")}
        </button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </Modal>
  );
}

const CHANNEL_ICONS: Record<number, LucideIcon> = {
  [ChannelType.VOICE]: Volume2,
  [ChannelType.STAGE]: Radio,
  [ChannelType.ANNOUNCEMENT]: Megaphone,
  [ChannelType.FORUM]: MessagesSquare,
  [ChannelType.MEDIA]: ImageIcon,
};

function CreateChannelModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { setView, dispatch } = useApp();
  const [name, setName] = useState("");
  const [type, setType] = useState<number>(ChannelType.TEXT);
  const [error, setError] = useState("");
  // Put it in a category that already holds the same kind of channel (forums and media sit with text).
  const kin = (x: number) =>
    x === type ||
    (type === ChannelType.STAGE && x === ChannelType.VOICE) ||
    ((type === ChannelType.FORUM || type === ChannelType.MEDIA) && x === ChannelType.TEXT);
  const parent =
    server.channels.find((c) => c.type === ChannelType.CATEGORY && server.channels.some((x) => x.parent_id === c.id && x.type === type)) ??
    server.channels.find((c) => c.type === ChannelType.CATEGORY && server.channels.some((x) => x.parent_id === c.id && kin(x.type)));

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const c = await api<Channel>("POST", `/servers/${server.id}/channels`, { name, type, parent_id: parent?.id });
      // Add it now so opening it doesn't race the gateway's CHANNEL_CREATE.
      dispatch({ type: "dispatch", t: "CHANNEL_CREATE", d: c });
      if (c.type === ChannelType.TEXT || c.type === ChannelType.FORUM || c.type === ChannelType.MEDIA) setView({ kind: "server", serverId: server.id, channelId: c.id });
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    }
  };

  return (
    <Modal title={t("common.server.create_channel")} onClose={onClose}>
      <form onSubmit={submit} className="stack">
        <fieldset className="row">
          <label>
            <input type="radio" name="type" checked={type === ChannelType.TEXT} onChange={() => setType(ChannelType.TEXT)} />{" "}
            # {t("common.server.channel_type_text")}
          </label>
          <label>
            <input type="radio" name="type" checked={type === ChannelType.VOICE} onChange={() => setType(ChannelType.VOICE)} />{" "}
            <Volume2 /> {t("common.server.channel_type_voice")}
          </label>
          <label>
            <input type="radio" name="type" checked={type === ChannelType.STAGE} onChange={() => setType(ChannelType.STAGE)} />{" "}
            <Radio /> {t("common.server.channel_type_stage")}
          </label>
          <label>
            <input type="radio" name="type" checked={type === ChannelType.FORUM} onChange={() => setType(ChannelType.FORUM)} />{" "}
            <MessagesSquare /> {t("common.server.channel_type_forum")}
          </label>
          <label>
            <input type="radio" name="type" checked={type === ChannelType.MEDIA} onChange={() => setType(ChannelType.MEDIA)} />{" "}
            <ImageIcon /> {t("common.server.channel_type_media")}
          </label>
        </fieldset>
        <label>
          {t("common.server.channel_name")}
          <input value={name} onChange={(e) => setName(e.target.value)} required maxLength={100} autoFocus />
        </label>
        {error && <p className="error" role="alert">{error}</p>}
        <button className="primary" type="submit">
          {t("common.server.create")}
        </button>
      </form>
    </Modal>
  );
}

export function MentionBadge({ count }: { count: number }) {
  const { t } = useT();
  if (!count) return null;
  return (
    <span className="mention-badge" aria-label={t("common.unread.mentions", { count })}>
      {count > 99 ? "99+" : count}
    </span>
  );
}

function UserBar() {
  const { state, status, setStatus, logout, connection } = useApp();
  const { t, locale, locales, setLocale } = useT();
  const { theme, setTheme, openSettings } = useUi();
  const { update } = useSettings();
  const voice = useVoice();
  const [menu, setMenu] = useState(false);
  const me = state.me;
  if (!me) return null;
  const pick = (fn: () => void) => () => {
    fn();
    setMenu(false);
  };
  return (
    <footer className="user-bar">
      <button className="user-chip" onClick={() => setMenu(!menu)} aria-haspopup="menu" aria-expanded={menu}>
        <Avatar user={me} size={32} status={status === "invisible" ? "offline" : status} />
        <span className="user-bar-name">
          <strong className="truncate">{displayName(me)}</strong>
          <span className="muted truncate">
            {connection === "ready" ? t(`common.status.${status}`) : t(`common.connection.${connection === "connecting" ? "connecting" : "reconnecting"}`)}
          </span>
        </span>
      </button>
      {voice.room && (
        <>
          {voice.canSpeak && (
          <button className={`icon-button ${voice.muted ? "off" : ""}`} onClick={voice.toggleMute} aria-pressed={voice.muted} aria-label={t("common.voice.mute")} title={t("common.voice.mute")}>
            {voice.muted ? <MicOff /> : <Mic />}
          </button>
          )}
          <button className={`icon-button ${voice.deafened ? "off" : ""}`} onClick={voice.toggleDeafen} aria-pressed={voice.deafened} aria-label={t("common.voice.deafen")} title={t("common.voice.deafen")}>
            {voice.deafened ? <HeadphoneOff /> : <Headphones />}
          </button>
        </>
      )}
      <button className="icon-button settings-gear" onClick={() => openSettings()} aria-label={t("common.usettings.title")} title={t("common.usettings.title")}>
        <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">
          <path
            fill="currentColor"
            d="M19.14 12.94c.04-.31.06-.63.06-.94s-.02-.63-.06-.94l2.03-1.58a.5.5 0 0 0 .12-.64l-1.92-3.32a.5.5 0 0 0-.6-.22l-2.39.96a7.03 7.03 0 0 0-1.63-.94l-.36-2.54A.5.5 0 0 0 13.9 2h-3.84a.5.5 0 0 0-.49.42l-.36 2.54c-.59.24-1.13.56-1.63.94l-2.39-.96a.5.5 0 0 0-.6.22L2.67 8.48a.5.5 0 0 0 .12.64l2.03 1.58c-.04.31-.07.63-.07.94s.03.63.07.94l-2.03 1.58a.5.5 0 0 0-.12.64l1.92 3.32c.13.22.39.3.6.22l2.39-.96c.5.38 1.04.7 1.63.94l.36 2.54c.05.24.25.42.49.42h3.84c.24 0 .45-.18.49-.42l.36-2.54c.59-.24 1.13-.56 1.63-.94l2.39.96c.22.08.47 0 .6-.22l1.92-3.32a.5.5 0 0 0-.12-.64l-2.03-1.58ZM12 15.6A3.6 3.6 0 1 1 12 8.4a3.6 3.6 0 0 1 0 7.2Z"
          />
        </svg>
      </button>
      {menu && (
        <ul className="user-menu" role="menu">
          <li role="none">
            <button role="menuitem" onClick={pick(() => openSettings("profile"))}>
              <Pencil /> {t("common.profile.edit")}
            </button>
          </li>
          <hr />
          {["online", "idle", "dnd", "invisible"].map((s) => (
            <li key={s} role="none">
              <button role="menuitemradio" aria-checked={status === s} onClick={pick(() => setStatus(s))}>
                <span className={`presence-dot ${s}`} aria-hidden="true" /> {t(`common.status.${s}`)} {status === s && <Check className="menu-check" />}
              </button>
            </li>
          ))}
          <hr />
          {THEMES.map((th) => (
            <li key={th} role="none">
              <button role="menuitemradio" aria-checked={theme === th} onClick={pick(() => {
                  setTheme(th);
                  update({ theme: th });
                })}>
                <Palette /> {t(`common.theme.${th}`)} {theme === th && <Check className="menu-check" />}
              </button>
            </li>
          ))}
          {locales.length > 1 && (
            <>
              <hr />
              {locales.map((l) => (
                <li key={l.code} role="none">
                  <button role="menuitemradio" aria-checked={locale === l.code} onClick={pick(() => {
                      setLocale(l.code);
                      update({ locale: l.code });
                    })}>
                    <Globe /> {l.code} {locale === l.code && <Check className="menu-check" />}
                  </button>
                </li>
              ))}
            </>
          )}
          <hr />
          <li role="none">
            <button role="menuitem" className="danger" onClick={pick(logout)}>
              <LogOut /> {t("common.nav.log_out")}
            </button>
          </li>
        </ul>
      )}
    </footer>
  );
}
