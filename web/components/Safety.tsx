"use client";

import { useEffect, useState } from "react";
import { BadgeCheck, Ban, EyeOff, Gauge, ShieldCheck } from "lucide-react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { User } from "@/lib/types";
import { useApp } from "./AppContext";
import { Logo } from "./Logo";

/** Notes only I can see, shown at the bottom of whatever chat is open. */
export function EphemeralNotes() {
  const { t } = useT();
  const { state, dispatch } = useApp();
  if (!state.ephemeral.length) return null;
  return (
    <>
      {state.ephemeral.map((n) => (
        <li key={n.id} className="message ephemeral" aria-label={`${t("common.safety.system_name")}: ${n.content}`}>
          <span className="avatar-button system-avatar" aria-hidden="true">
            <Logo size={24} />
          </span>
          <div className="message-body">
            <div className="message-meta">
              <span className="author">{t("common.safety.system_name")}</span>
              <span className="app-tag official-tag">{t("common.safety.system_tag")}</span>
              <time dateTime={n.created_at} className="muted">
                {new Date(n.created_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}
              </time>
            </div>
            <div className="message-content">{n.content}</div>
            <p className="ephemeral-foot muted small">
              <EyeOff aria-hidden="true" /> {t("common.safety.only_you")} ·{" "}
              <button className="link" onClick={() => dispatch({ type: "dismiss_ephemeral", id: n.id })}>
                {t("common.safety.dismiss")}
              </button>
            </p>
          </div>
        </li>
      ))}
    </>
  );
}

/** "Slowmode turned on by itself" above the message box, while it lasts. */
export function AutoSlowmodeBanner({ channelId }: { channelId: string }) {
  const { t } = useT();
  const { state } = useApp();
  const info = state.autoSlowmode[channelId];
  const [, tick] = useState(0);
  const ends = info ? new Date(info.ends_at).getTime() : 0;
  useEffect(() => {
    if (!ends) return;
    const id = setInterval(() => tick((x) => x + 1), 15_000);
    return () => clearInterval(id);
  }, [ends]);
  if (!info || ends <= Date.now()) return null;
  const minutes = Math.max(1, Math.ceil((ends - Date.now()) / 60_000));
  return (
    <div className="auto-slowmode" role="status">
      <Gauge aria-hidden="true" />
      <span>{t("common.safety.auto_slowmode", { seconds: info.seconds, minutes })}</span>
    </div>
  );
}

/** Block or unblock someone, with a short confirmation before blocking. */
export function useBlock(user: User | null | undefined) {
  const { t } = useT();
  const { state } = useApp();
  const [error, setError] = useState("");
  const blocked = !!user && state.relationships[user.id]?.type === 2;
  const toggle = async () => {
    if (!user) return false;
    setError("");
    try {
      if (blocked) {
        await api("DELETE", `/users/@me/relationships/${user.id}`);
      } else {
        if (!confirm(t("common.safety.block_confirm", { name: user.display_name || user.username }))) return false;
        await api("PUT", `/users/@me/relationships/${user.id}`, { type: 2 });
      }
      return true;
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
      return false;
    }
  };
  return { blocked, toggle, error };
}

export function BlockButton({ user, onDone, className = "" }: { user: User; onDone?: () => void; className?: string }) {
  const { t } = useT();
  const { blocked, toggle, error } = useBlock(user);
  return (
    <>
      <button
        className={`${blocked ? "" : "danger"} ${className}`}
        onClick={async () => {
          if (await toggle()) onDone?.();
        }}
      >
        {blocked ? <ShieldCheck aria-hidden="true" /> : <Ban aria-hidden="true" />} {blocked ? t("common.safety.unblock") : t("common.safety.block")}
      </button>
      {error && (
        <span className="error small" role="alert">
          {error}
        </span>
      )}
    </>
  );
}

/** A message from someone I blocked, folded away until I choose to look. */
export function BlockedMessage({ onShow }: { onShow: () => void }) {
  const { t } = useT();
  return (
    <div className="blocked-message muted small">
      <Ban aria-hidden="true" />
      <span>{t("common.safety.blocked_message")}</span>
      <button className="link" onClick={onShow}>
        {t("common.safety.show")}
      </button>
    </div>
  );
}

/** Shield icon in a DM's header: block or unblock the other person. */
export function DmBlockButton({ user }: { user: User }) {
  const { t } = useT();
  const { blocked, toggle } = useBlock(user);
  const label = blocked ? t("common.safety.unblock") : t("common.safety.block");
  return (
    <button className={`icon-button ${blocked ? "on" : ""}`} onClick={toggle} title={label} aria-label={label} aria-pressed={blocked}>
      <Ban aria-hidden="true" />
    </button>
  );
}

/** Where a blocked DM's message box would be. */
export function BlockedComposer({ user }: { user: User }) {
  const { t } = useT();
  const { toggle } = useBlock(user);
  return (
    <div className="composer-locked" role="status">
      <Ban aria-hidden="true" />
      <span>{t("common.safety.you_blocked", { name: user.display_name || user.username })}</span>
      <button onClick={toggle}>{t("common.safety.unblock")}</button>
    </div>
  );
}

/** The mark on the official account's name. Nobody else can have it. */
export function OfficialTag() {
  const { t } = useT();
  return (
    <span className="app-tag official-tag" title={t("common.official.tag_hint")}>
      <BadgeCheck aria-hidden="true" /> {t("common.official.tag")}
    </span>
  );
}

export function OfficialCheck() {
  const { t } = useT();
  return <BadgeCheck className="official-check" aria-label={t("common.official.tag")} />;
}

/** In place of the message box in the official account's DM: you can't reply, and a reminder. */
export function OfficialComposer() {
  const { t } = useT();
  return (
    <div className="composer-locked official-locked" role="note">
      <BadgeCheck aria-hidden="true" />
      <span>
        <strong>{t("common.official.cant_reply")}</strong> {t("common.official.notice")}
      </span>
    </div>
  );
}
