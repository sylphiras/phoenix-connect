"use client";

import { ProfileExtras } from "./Activity";
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { hexColor } from "@/lib/settings";
import { useUi } from "@/lib/ui";
import { displayName, has, Perm, type Channel, type Member, type Profile, type Server, type User } from "@/lib/types";
import { useApp } from "./AppContext";
import { Avatar, ServerIcon } from "./Avatar";
import { Markdown } from "./Markdown";
import { Modal } from "./Modal";
import { MemberModal } from "./Moderation";
import { Bug, Egg, Flame, Gem, Hammer, Handshake, Heart, Hourglass, Languages, LifeBuoy, MessageCircle, PartyPopper, Pencil, Shield, ShieldCheck, Star, UserCheck, UserPlus, Wrench } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { Logo } from "./Logo";
import { ProfileEffect } from "./Cosmetics";

const BADGE_ICONS: Record<string, LucideIcon> = {
  early_phoenix: Egg,
  bug_hunter: Bug,
  translator: Languages,
  partner: Handshake,
  supporter: Heart,
  plus: Gem,
  flare: Flame,
  staff: Shield,
  moderator: Hammer,
  developer: Wrench,
  support: LifeBuoy,
  community_team: PartyPopper,
};

/** A badge's icon: the Phoenix mark for founders, a Lucide icon for the rest. */
export function BadgeIcon({ id }: { id: string }) {
  if (id === "founder") return <Logo size={18} className={`badge-icon badge-${id}`} />;
  const Icon = BADGE_ICONS[id] ?? Star;
  return <Icon className={`badge-icon badge-${id}`} aria-hidden="true" />;
}

interface Anchor {
  x: number;
  y: number;
}

interface ProfileCtx {
  /** Show someone's profile card next to what was clicked. Pass the server to show their roles there. */
  openProfile: (user: User, at: React.MouseEvent | Anchor, server?: Server) => void;
  openFullProfile: (user: User, server?: Server) => void;
}

const Ctx = createContext<ProfileCtx | null>(null);

export function useProfile() {
  const c = useContext(Ctx);
  if (!c) throw new Error("useProfile outside ProfileProvider");
  return c;
}

export function ProfileProvider({ children }: { children: ReactNode }) {
  const [pop, setPop] = useState<{ user: User; at: Anchor; server?: Server } | null>(null);
  const [full, setFull] = useState<{ user: User; server?: Server } | null>(null);
  const [manage, setManage] = useState<{ server: Server; member: Member } | null>(null);
  const openProfile = useCallback((user: User, at: React.MouseEvent | Anchor, server?: Server) => {
    let anchor: Anchor;
    if ("currentTarget" in at && at.currentTarget instanceof Element) {
      const r = at.currentTarget.getBoundingClientRect();
      anchor = { x: r.right + 8, y: r.top };
    } else anchor = at as Anchor;
    setPop({ user, at: anchor, server });
  }, []);
  const openFullProfile = useCallback((user: User, server?: Server) => {
    setPop(null);
    setFull({ user, server });
  }, []);
  return (
    <Ctx.Provider value={{ openProfile, openFullProfile }}>
      {children}
      {pop && (
        <ProfilePopout
          key={pop.user.id}
          {...pop}
          onClose={() => setPop(null)}
          onFull={() => openFullProfile(pop.user, pop.server)}
          onManage={(member) => {
            if (pop.server) setManage({ server: pop.server, member });
            setPop(null);
          }}
        />
      )}
      {full && <FullProfile {...full} onClose={() => setFull(null)} />}
      {manage && <MemberModal server={manage.server} member={manage.member} onClose={() => setManage(null)} />}
    </Ctx.Provider>
  );
}

function useProfileData(user: User, server?: Server) {
  const { state } = useApp();
  const [data, setData] = useState<Profile | null>(null);
  useEffect(() => {
    api<Profile>("GET", `/users/${user.id}/profile${server ? `?server_id=${server.id}` : ""}`)
      .then(setData)
      .catch(() => {});
  }, [user.id, server]);
  // Live edits (USER_UPDATE) win over the fetched copy.
  const live: User = user.id === state.me?.id && state.me ? state.me : { ...user, ...data?.user, ...findUser(state, user.id) };
  return { data, user: live, setData };
}

function findUser(state: ReturnType<typeof useApp>["state"], id: string): Partial<User> {
  for (const list of Object.values(state.members)) {
    const m = list.find((x) => x.user.id === id);
    if (m) return m.user;
  }
  return {};
}

/** The banner, avatar, names, badges, and bio. Also used as the live preview in profile settings. */
export function ProfileCard({
  user,
  member,
  server,
  status,
  children,
  big,
}: {
  user: User;
  member?: Member | null;
  server?: Server;
  status?: string;
  children?: ReactNode;
  big?: boolean;
}) {
  const { t } = useT();
  // A per-server profile wins over the main one in that server.
  const banner = member?.banner_url || user.banner_url;
  const bio = member?.bio || user.bio;
  const pronouns = member?.pronouns || user.pronouns;
  const themed = user.theme_primary != null || user.theme_accent != null;
  const primary = hexColor(user.theme_primary);
  const themeAccent = hexColor(user.theme_accent);
  const accent = themeAccent ?? hexColor(user.accent_color) ?? "var(--accent)";
  const roles = server && member ? server.roles.filter((r) => member.roles.includes(r.id)).sort((a, b) => b.position - a.position) : [];
  const style = { "--profile-accent": accent } as React.CSSProperties & Record<string, string>;
  if (themed) {
    style["--profile-primary"] = primary ?? "#1e1f22";
    style["--profile-secondary"] = themeAccent ?? primary ?? "#1e1f22";
  }
  return (
    <div className={`profile-card ${big ? "big" : ""} ${themed ? "themed" : ""}`} style={style}>
      <ProfileEffect user={user} />
      <div className="profile-banner" style={banner ? { backgroundImage: `url("${banner}")` } : undefined} />
      <div className="profile-head">
        <span className="profile-avatar">
          <Avatar user={user} size={big ? 96 : 80} status={status} src={member?.avatar_url} />
        </span>
        {user.badges.length > 0 && (
          <ul className="profile-badges" aria-label={t("common.profile.badges")}>
            {user.badges.map((b) => (
              <li key={b.id} title={t(`common.badges.${b.id}`)}>
                <BadgeIcon id={b.id} />
                <span className="sr-only">{t(`common.badges.${b.id}`)}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="profile-inner">
        <div className="profile-names">
          <h2 className="profile-name">{member?.nickname || displayName(user)}</h2>
          <div className="profile-username">
            {user.username}
            {pronouns && <span> · {pronouns}</span>}
          </div>
          {user.status_text && <div className="profile-status">{user.status_text}</div>}
        </div>
        {bio && (
          <section>
            <h3>{t("common.profile.about")}</h3>
            <div className="profile-bio">
              <Markdown text={bio} />
            </div>
          </section>
        )}
        <section>
          <h3>{t("common.profile.member_since")}</h3>
          <div className="profile-since">
            <span title={t("common.profile.on_phoenix")} className="with-icon"><Logo size={16} /> {new Date(user.created_at).toLocaleDateString(undefined, { dateStyle: "medium" })}</span>
            {member && server && (
              <span title={server.name}>
                · {server.name}: {new Date(member.joined_at).toLocaleDateString(undefined, { dateStyle: "medium" })}
              </span>
            )}
          </div>
        </section>
        {roles.length > 0 && (
          <section>
            <h3>{t("common.profile.roles", { count: roles.length })}</h3>
            <ul className="profile-roles">
              {roles.map((r) => (
                <li key={r.id}>
                  <span className="role-dot" style={{ background: hexColor(r.color || null) ?? "var(--faint)" }} />
                  {r.name}
                </li>
              ))}
            </ul>
          </section>
        )}
        {children}
      </div>
    </div>
  );
}

function NoteBox({ userId, initial }: { userId: string; initial: string }) {
  const { t } = useT();
  const [note, setNote] = useState(initial);
  const saved = useRef(initial);
  useEffect(() => {
    setNote(initial);
    saved.current = initial;
  }, [initial]);
  const save = () => {
    if (note === saved.current) return;
    saved.current = note;
    api("PUT", `/users/@me/notes/${userId}`, { note }).catch(() => {});
  };
  return (
    <section>
      <h3>
        <label htmlFor={`note-${userId}`}>{t("common.profile.note")}</label>
      </h3>
      <textarea
        id={`note-${userId}`}
        className="profile-note"
        rows={2}
        maxLength={256}
        placeholder={t("common.profile.note_placeholder")}
        value={note}
        onChange={(e) => setNote(e.target.value)}
        onBlur={save}
      />
    </section>
  );
}

function useActions(user: User, data: Profile | null, setData: (p: Profile) => void) {
  const { dispatch, setView } = useApp();
  const [error, setError] = useState("");
  const message = async () => {
    try {
      const c = await api<Channel>("POST", "/users/@me/channels", { recipient_ids: [user.id] });
      dispatch({ type: "dispatch", t: "CHANNEL_CREATE", d: c });
      setView({ kind: "home", dmId: c.id });
      return true;
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
      return false;
    }
  };
  const addFriend = async () => {
    try {
      const r = await api<{ type: number }>("POST", "/users/@me/relationships", { username: user.username });
      if (data) setData({ ...data, relationship: r.type, is_friend: r.type === 1 });
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  return { message, addFriend, error };
}

function ProfileButtons({
  user,
  data,
  setData,
  server,
  onDone,
  onManage,
  onFull,
}: {
  user: User;
  data: Profile | null;
  setData: (p: Profile) => void;
  server?: Server;
  onDone: () => void;
  onManage?: (m: Member) => void;
  onFull?: () => void;
}) {
  const { t } = useT();
  const { state } = useApp();
  const ui = useUi();
  const self = user.id === state.me?.id;
  const { message, addFriend, error } = useActions(user, data, setData);
  const canManage =
    !!server &&
    !self &&
    [Perm.KICK_MEMBERS, Perm.BAN_MEMBERS, Perm.MODERATE_MEMBERS, Perm.MANAGE_ROLES].some((p) => has(server.permissions, p));
  const rel = data?.relationship;
  return (
    <>
      <div className="profile-actions">
        {self ? (
          <button
            className="primary"
            onClick={() => {
              onDone();
              ui.openSettings("profile");
            }}
          >
            <Pencil /> {t("common.profile.edit")}
          </button>
        ) : (
          <>
            {rel !== 2 && (
              <button className="primary" onClick={async () => (await message()) && onDone()}>
                <MessageCircle /> {t("common.profile.message")}
              </button>
            )}
            {rel == null && <button onClick={addFriend}><UserPlus /> {t("common.profile.add_friend")}</button>}
            {rel === 4 && (
              <button disabled title={t("common.profile.request_sent")}>
                <Hourglass /> {t("common.profile.request_sent")}
              </button>
            )}
            {rel === 3 && <button onClick={addFriend}><UserCheck /> {t("common.profile.accept_request")}</button>}
          </>
        )}
        {onFull && <button onClick={onFull}>{t("common.profile.view_full")}</button>}
        {canManage && data?.member && onManage && <button onClick={() => onManage(data.member!)}><ShieldCheck /> {t("common.profile.manage")}</button>}
      </div>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
    </>
  );
}

function ProfilePopout({
  user: initialUser,
  at,
  server,
  onClose,
  onFull,
  onManage,
}: {
  user: User;
  at: Anchor;
  server?: Server;
  onClose: () => void;
  onFull: () => void;
  onManage: (m: Member) => void;
}) {
  const { t } = useT();
  const { state } = useApp();
  const ref = useRef<HTMLDivElement>(null);
  const { data, user, setData } = useProfileData(initialUser, server);
  const [pos, setPos] = useState<{ left: number; top: number }>({ left: at.x, top: at.y });
  const status = user.id === state.me?.id ? "online" : state.presences[user.id] ?? data?.status ?? "offline";

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    let left = at.x;
    if (left + w > window.innerWidth - 8) left = at.x - w - 16;
    left = Math.max(8, Math.min(left, window.innerWidth - w - 8));
    const top = Math.max(8, Math.min(at.y, window.innerHeight - h - 8));
    setPos({ left, top });
  }, [at, data]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    const click = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node) && !(e.target as Element).closest?.("dialog")) onClose();
    };
    window.addEventListener("keydown", key);
    const id = setTimeout(() => window.addEventListener("mousedown", click), 0);
    ref.current?.focus();
    return () => {
      clearTimeout(id);
      window.removeEventListener("keydown", key);
      window.removeEventListener("mousedown", click);
    };
  }, [onClose]);

  return (
    <>
      <div className="popout-scrim" onClick={onClose} aria-hidden="true" />
      <div
        ref={ref}
        className="profile-popout"
        role="dialog"
        aria-label={t("common.profile.title", { name: displayName(user) })}
        tabIndex={-1}
        style={{ left: pos.left, top: pos.top }}
      >
        <ProfileCard user={user} member={data?.member} server={server} status={status}>
          <ProfileExtras userId={user.id} activities={data?.activities} connections={data?.connections} />
          {user.id !== state.me?.id && <NoteBox userId={user.id} initial={data?.note ?? ""} />}
          <ProfileButtons user={user} data={data} setData={setData} server={server} onDone={onClose} onManage={onManage} onFull={onFull} />
        </ProfileCard>
      </div>
    </>
  );
}

function FullProfile({ user: initialUser, server, onClose }: { user: User; server?: Server; onClose: () => void }) {
  const { t } = useT();
  const { state, setView } = useApp();
  const { data, user, setData } = useProfileData(initialUser, server);
  const [tab, setTab] = useState<"about" | "servers" | "friends">("about");
  const self = user.id === state.me?.id;
  const status = self ? "online" : state.presences[user.id] ?? data?.status ?? "offline";
  return (
    <Modal title={displayName(user)} onClose={onClose}>
      <div className="full-profile">
        <ProfileCard user={user} member={data?.member} server={server} status={status} big>
          <ProfileButtons user={user} data={data} setData={setData} server={server} onDone={onClose} />
        </ProfileCard>
        {!self && (
          <>
            <div className="tabs" role="tablist">
              {(["about", "servers", "friends"] as const).map((k) => (
                <button key={k} role="tab" aria-selected={tab === k} className={tab === k ? "active" : ""} onClick={() => setTab(k)}>
                  {k === "about"
                    ? t("common.profile.tab_about")
                    : k === "servers"
                      ? t("common.profile.mutual_servers", { count: data?.mutual_servers.length ?? 0 })
                      : t("common.profile.mutual_friends", { count: data?.mutual_friends.length ?? 0 })}
                </button>
              ))}
            </div>
            {tab === "about" && (
              <>
                <ProfileExtras userId={user.id} activities={data?.activities} connections={data?.connections} />
                <NoteBox userId={user.id} initial={data?.note ?? ""} />
              </>
            )}
            {tab === "servers" && (
              <ul className="mutual-list">
                {data?.mutual_servers.length === 0 && <li className="muted">{t("common.profile.none_servers")}</li>}
                {data?.mutual_servers.map((s) => (
                  <li key={s.id}>
                    <button
                      onClick={() => {
                        if (state.servers[s.id]) setView({ kind: "server", serverId: s.id });
                        onClose();
                      }}
                    >
                      <span className="mutual-icon">
                        <ServerIcon name={s.name} icon={s.icon_url} size={32} />
                      </span>
                      <span className="truncate">{s.name}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {tab === "friends" && (
              <ul className="mutual-list">
                {data?.mutual_friends.length === 0 && <li className="muted">{t("common.profile.none_friends")}</li>}
                {data?.mutual_friends.map((f) => (
                  <li key={f.id}>
                    <span className="mutual-row">
                      <Avatar user={f} size={32} status={state.presences[f.id]} />
                      <span className="truncate">{displayName(f)}</span>
                      <span className="muted small">{f.username}</span>
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}
