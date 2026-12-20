"use client";

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, type DiscoveryServer, type Message, type Server, type WelcomeChannel } from "@/lib/types";
import { useApp } from "./AppContext";
import { ServerIcon } from "./Avatar";
import { NavButton } from "./HeaderControls";
import { Modal } from "./Modal";
import { onboardingPending, OnboardingModal } from "./Onboarding";
import { ArrowRight, Compass, X } from "lucide-react";

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

export const CATEGORIES = ["gaming", "music", "education", "science_tech", "entertainment", "creators", "art", "anime", "sports", "other"];

const welcomeKey = (sid: string) => `phoenix_welcome_${sid}`;

/** Shows rules screening, then the welcome screen, when you open a community server. */
export function CommunityGate({ server }: { server: Server }) {
  const [screening, setScreening] = useState(false);
  const [onboarding, setOnboarding] = useState(false);
  const [welcome, setWelcome] = useState(false);
  const pending = rulesPending(server);
  const toOnboard = onboardingPending(server);
  useEffect(() => {
    if (pending) {
      setScreening(true);
      return;
    }
    if (toOnboard) {
      setOnboarding(true);
      return;
    }
    if (server.community && server.welcome_screen?.enabled && !localStorage.getItem(welcomeKey(server.id))) setWelcome(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id, pending, toOnboard]);
  // Anywhere in the app can ask to show the rules again (for example the composer).
  useEffect(() => {
    const open = (e: Event) => (e as CustomEvent).detail === server.id && setScreening(true);
    const openOb = (e: Event) => (e as CustomEvent).detail === server.id && setOnboarding(true);
    window.addEventListener("phoenix:screening", open);
    window.addEventListener("phoenix:onboarding", openOb);
    return () => {
      window.removeEventListener("phoenix:screening", open);
      window.removeEventListener("phoenix:onboarding", openOb);
    };
  }, [server.id]);
  if (screening && pending) return <ScreeningModal server={server} onClose={() => setScreening(false)} />;
  if (onboarding && !pending && server.onboarding?.enabled) return <OnboardingModal server={server} onClose={() => setOnboarding(false)} />;
  if (welcome)
    return (
      <WelcomeModal
        server={server}
        onClose={() => {
          localStorage.setItem(welcomeKey(server.id), "1");
          setWelcome(false);
        }}
      />
    );
  return null;
}

/** Still has to accept this server's rules. */
export const rulesPending = (server: Server) =>
  !!server.screening?.enabled && (server.member?.rules_accepted === undefined ? !!server.member?.pending : !server.member.rules_accepted);

export function openScreening(serverId: string) {
  window.dispatchEvent(new CustomEvent("phoenix:screening", { detail: serverId }));
}

function ScreeningModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const [agreed, setAgreed] = useState(false);
  const [error, setError] = useState("");
  const sc = server.screening!;
  return (
    <Modal title={t("common.community.rules_title", { name: server.name })} onClose={onClose}>
      <form
        className="stack screening"
        onSubmit={async (e) => {
          e.preventDefault();
          try {
            await api("PUT", `/servers/${server.id}/screening/@me`);
            onClose();
          } catch (err) {
            setError(errText(err));
          }
        }}
      >
        {sc.description && <p>{sc.description}</p>}
        <ol className="rules-list">
          {sc.rules.map((r, i) => (
            <li key={i}>{r}</li>
          ))}
        </ol>
        <label className="check">
          <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} />
          {t("common.community.agree")}
        </label>
        {error && <p className="error" role="alert">{error}</p>}
        <div className="row">
          <button type="button" onClick={onClose}>
            {t("common.community.later")}
          </button>
          <button className="primary" type="submit" disabled={!agreed}>
            {t("common.community.accept")}
          </button>
        </div>
      </form>
    </Modal>
  );
}

function WelcomeModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { setView } = useApp();
  const ws = server.welcome_screen!;
  const channels = ws.channels
    .map((w) => ({ w, c: server.channels.find((c) => c.id === w.channel_id) }))
    .filter((x) => x.c);
  return (
    <Modal title={t("common.community.welcome_title", { name: server.name })} onClose={onClose}>
      <div className="stack welcome-screen">
        <div className="welcome-hero">
          <ServerIcon name={server.name} icon={server.icon_url} />
          {ws.description && <p>{ws.description}</p>}
        </div>
        {channels.length > 0 && <h3 className="small muted">{t("common.community.welcome_channels")}</h3>}
        <ul className="welcome-channels">
          {channels.map(({ w, c }) => (
            <li key={w.channel_id}>
              <button
                className="link-row"
                onClick={() => {
                  setView({ kind: "server", serverId: server.id, channelId: c!.id });
                  onClose();
                }}
              >
                <span className="welcome-emoji" aria-hidden="true">
                  {w.emoji || "#"}
                </span>
                <span className="stack tight grow">
                  <strong className="truncate">#{c!.name}</strong>
                  {w.description && <span className="muted small truncate">{w.description}</span>}
                </span>
              </button>
            </li>
          ))}
        </ul>
        <button className="primary" onClick={onClose}>
          {t("common.community.lets_go")}
        </button>
      </div>
    </Modal>
  );
}

/** "Name joined the server." */
export function JoinMessage({ message }: { message: Message }) {
  const { t } = useT();
  const name = message.author?.display_name || message.author?.username || "?";
  const lines = ["join_1", "join_2", "join_3", "join_4"];
  // Pick a line from the id, so it stays the same on every client.
  const line = lines[Number(BigInt(message.id) % BigInt(lines.length))];
  return (
    <div className="join-message">
      <ArrowRight className="join-arrow" aria-hidden="true" /> {t(`common.community.${line}`, { name })}{" "}
      <time className="muted small" dateTime={message.created_at}>
        {new Date(message.created_at).toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" })}
      </time>
    </div>
  );
}

// ---------- Settings tab ----------

export function CommunityTab({ server }: { server: Server }) {
  const { t } = useT();
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const save = async (patch: Record<string, unknown>) => {
    setError("");
    setSaved(false);
    try {
      await api("PATCH", `/servers/${server.id}`, patch);
      setSaved(true);
      return true;
    } catch (e) {
      setError(errText(e));
      return false;
    }
  };
  const text = server.channels.filter((c) => c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT);
  const visible = server.channels.filter((c) => c.type !== ChannelType.CATEGORY);
  const [rules, setRules] = useState((server.screening?.rules ?? []).join("\n"));
  const [rulesIntro, setRulesIntro] = useState(server.screening?.description ?? "");
  const [screenOn, setScreenOn] = useState(!!server.screening?.enabled);
  const [wDesc, setWDesc] = useState(server.welcome_screen?.description ?? "");
  const [wOn, setWOn] = useState(!!server.welcome_screen?.enabled);
  const [wChannels, setWChannels] = useState<WelcomeChannel[]>(server.welcome_screen?.channels ?? []);
  const [category, setCategory] = useState(server.discovery_category ?? "");
  const [keywords, setKeywords] = useState(server.discovery_keywords ?? "");

  const status = (
    <>
      {error && <p className="error" role="alert">{error}</p>}
      {saved && <p className="success">{t("common.settings.saved")}</p>}
    </>
  );

  if (!server.community) {
    return (
      <div className="stack">
        <p>{t("common.community.intro")}</p>
        <ul className="muted small">
          <li>{t("common.community.intro_screening")}</li>
          <li>{t("common.community.intro_welcome")}</li>
          <li>{t("common.community.intro_discovery")}</li>
        </ul>
        {(server.verification_level ?? 0) < 1 && <p className="muted small">{t("common.community.needs_verification")}</p>}
        <button className="primary" onClick={() => save({ verification_level: Math.max(1, server.verification_level ?? 0), community: true })}>
          {t("common.community.enable")}
        </button>
        {status}
      </div>
    );
  }

  return (
    <div className="stack">
      <fieldset className="stack">
        <legend>{t("common.community.channels")}</legend>
        <label>
          {t("common.community.rules_channel")}
          <select value={server.rules_channel_id ?? ""} onChange={(e) => save({ rules_channel_id: e.target.value })}>
            <option value="">{t("common.settings.none")}</option>
            {text.map((c) => (
              <option key={c.id} value={c.id}>
                #{c.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("common.community.system_channel")}
          <select value={server.system_channel_id ?? ""} onChange={(e) => save({ system_channel_id: e.target.value })}>
            <option value="">{t("common.settings.none")}</option>
            {text.map((c) => (
              <option key={c.id} value={c.id}>
                #{c.name}
              </option>
            ))}
          </select>
        </label>
        <label className="check">
          <input type="checkbox" checked={server.join_messages ?? true} onChange={(e) => save({ join_messages: e.target.checked })} />
          {t("common.community.join_messages")}
        </label>
      </fieldset>

      <fieldset className="stack">
        <legend>{t("common.community.screening")}</legend>
        <p className="muted small">{t("common.community.screening_hint")}</p>
        <label>
          {t("common.community.rules_intro")}
          <input value={rulesIntro} onChange={(e) => setRulesIntro(e.target.value)} maxLength={300} />
        </label>
        <label>
          {t("common.community.rules")}
          <textarea value={rules} onChange={(e) => setRules(e.target.value)} rows={5} placeholder={t("common.community.rules_placeholder")} />
        </label>
        <label className="check">
          <input type="checkbox" checked={screenOn} onChange={(e) => setScreenOn(e.target.checked)} />
          {t("common.community.screening_on")}
        </label>
        <button
          onClick={() =>
            save({
              screening: {
                enabled: screenOn,
                description: rulesIntro,
                rules: rules
                  .split("\n")
                  .map((r) => r.trim())
                  .filter(Boolean),
              },
            })
          }
        >
          {t("common.community.save_rules")}
        </button>
      </fieldset>

      <fieldset className="stack">
        <legend>{t("common.community.welcome")}</legend>
        <label>
          {t("common.community.welcome_desc")}
          <input value={wDesc} onChange={(e) => setWDesc(e.target.value)} maxLength={140} />
        </label>
        <ul className="tag-editor">
          {wChannels.map((w, i) => (
            <li key={w.channel_id}>
              <input
                className="emoji-input"
                value={w.emoji ?? ""}
                onChange={(e) => setWChannels(wChannels.map((x, j) => (j === i ? { ...x, emoji: e.target.value } : x)))}
                placeholder=":)"
                maxLength={8}
                aria-label={t("common.forum.tag_emoji")}
              />
              <span className="truncate">#{server.channels.find((c) => c.id === w.channel_id)?.name}</span>
              <input
                value={w.description}
                onChange={(e) => setWChannels(wChannels.map((x, j) => (j === i ? { ...x, description: e.target.value } : x)))}
                placeholder={t("common.community.welcome_channel_desc")}
                maxLength={50}
                aria-label={t("common.community.welcome_channel_desc")}
              />
              <button type="button" className="icon-button" onClick={() => setWChannels(wChannels.filter((_, j) => j !== i))} aria-label={t("common.actions.delete")}>
                <X />
              </button>
            </li>
          ))}
        </ul>
        {wChannels.length < 5 && (
          <select
            value=""
            aria-label={t("common.community.welcome_add")}
            onChange={(e) => e.target.value && setWChannels([...wChannels, { channel_id: e.target.value, description: "", emoji: null }])}
          >
            <option value="">{t("common.community.welcome_add")}</option>
            {visible
              .filter((c) => !wChannels.some((w) => w.channel_id === c.id))
              .map((c) => (
                <option key={c.id} value={c.id}>
                  #{c.name}
                </option>
              ))}
          </select>
        )}
        <label className="check">
          <input type="checkbox" checked={wOn} onChange={(e) => setWOn(e.target.checked)} />
          {t("common.community.welcome_on")}
        </label>
        <button onClick={() => save({ welcome_screen: { enabled: wOn, description: wDesc, channels: wChannels } })}>{t("common.community.save_welcome")}</button>
      </fieldset>

      <fieldset className="stack">
        <legend>{t("common.community.discovery")}</legend>
        <p className="muted small">{t("common.community.discovery_hint")}</p>
        <label>
          {t("common.community.category")}
          <select value={category} onChange={(e) => setCategory(e.target.value)}>
            <option value="">{t("common.settings.none")}</option>
            {CATEGORIES.map((c) => (
              <option key={c} value={c}>
                {t(`common.discover.cat_${c}`)}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("common.community.keywords")}
          <input value={keywords} onChange={(e) => setKeywords(e.target.value)} maxLength={200} placeholder={t("common.community.keywords_placeholder")} />
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={!!server.discoverable}
            onChange={(e) => save({ discovery_category: category, discovery_keywords: keywords, discoverable: e.target.checked })}
          />
          {t("common.community.listed")}
        </label>
        <button onClick={() => save({ discovery_category: category, discovery_keywords: keywords })}>{t("common.actions.save")}</button>
      </fieldset>

      {status}
      <button className="link danger" onClick={() => save({ community: false })}>
        {t("common.community.disable")}
      </button>
    </div>
  );
}

// ---------- Discovery ----------

export function DiscoverView() {
  const { t } = useT();
  const { setView, dispatch } = useApp();
  const [q, setQ] = useState("");
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("");
  const [servers, setServers] = useState<DiscoveryServer[] | null>(null);
  const [more, setMore] = useState(false);
  const [error, setError] = useState("");

  const load = (offset = 0) => {
    const p = new URLSearchParams({ offset: String(offset) });
    if (query) p.set("q", query);
    if (category) p.set("category", category);
    api<{ servers: DiscoveryServer[]; has_more: boolean }>("GET", `/discovery?${p}`)
      .then((r) => {
        setServers((cur) => (offset && cur ? [...cur, ...r.servers] : r.servers));
        setMore(r.has_more);
      })
      .catch((e) => setError(errText(e)));
  };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => load(), [query, category]);

  const join = async (s: DiscoveryServer) => {
    setError("");
    try {
      if (!s.joined) {
        const payload = await api<Server>("POST", `/discovery/${s.id}/join`);
        dispatch({ type: "dispatch", t: "SERVER_CREATE", d: payload });
      }
      setView({ kind: "server", serverId: s.id });
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <section className="chat discover" aria-label={t("common.discover.title")}>
      <header className="chat-header">
        <NavButton />
        <h1>
          <Compass aria-hidden="true" /> {t("common.discover.title")}
        </h1>
      </header>
      <div className="forum-body">
        <form
          className="row"
          onSubmit={(e) => {
            e.preventDefault();
            setQuery(q.trim());
          }}
        >
          <input type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("common.discover.search")} aria-label={t("common.discover.search")} />
          <button className="primary" type="submit">
            {t("common.discover.search_button")}
          </button>
        </form>
        <div className="tag-filter" role="group" aria-label={t("common.discover.categories")}>
          <button className={`tag-chip ${category === "" ? "on" : ""}`} aria-pressed={category === ""} onClick={() => setCategory("")}>
            {t("common.discover.all")}
          </button>
          {CATEGORIES.map((c) => (
            <button key={c} className={`tag-chip ${category === c ? "on" : ""}`} aria-pressed={category === c} onClick={() => setCategory(c)}>
              {t(`common.discover.cat_${c}`)}
            </button>
          ))}
        </div>
        {error && <p className="error" role="alert">{error}</p>}
        <ul className="discover-grid">
          {servers?.map((s) => (
            <li key={s.id} className="discover-card">
              <div className="row">
                <ServerIcon name={s.name} icon={s.icon_url} />
                <div className="stack tight grow">
                  <strong className="truncate">{s.name}</strong>
                  <span className="muted small">
                    {s.category ? t(`common.discover.cat_${s.category}`) : ""} · {t("common.discover.members", { count: s.member_count })}
                  </span>
                </div>
              </div>
              {s.description && <p className="post-snippet">{s.description}</p>}
              {s.keywords.length > 0 && (
                <div className="tag-chips">
                  {s.keywords.slice(0, 5).map((k) => (
                    <span key={k} className="tag-chip">
                      {k}
                    </span>
                  ))}
                </div>
              )}
              <button className={s.joined ? "" : "primary"} onClick={() => join(s)}>
                {t(s.joined ? "common.discover.open" : "common.discover.join")}
              </button>
            </li>
          ))}
          {servers?.length === 0 && <li className="muted empty">{t("common.discover.none")}</li>}
        </ul>
        {more && servers && (
          <button className="link" onClick={() => load(servers.length)}>
            {t("common.chat.load_more")}
          </button>
        )}
      </div>
    </section>
  );
}
