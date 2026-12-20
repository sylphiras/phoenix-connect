"use client";

import { useState } from "react";
import { BadgeCheck, Send, Users } from "lucide-react";
import { api } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { User } from "@/lib/types";
import { Avatar } from "../Avatar";
import { Markdown } from "../Markdown";
import { Empty, errText, formatDate, PageHeader, useLoad, type StaffMe } from "./shared";

interface Sent {
  id: string;
  sender: string | null;
  recipient: string | null;
  everyone: boolean;
  content: string;
  delivered: number;
  created_at: string;
}

const TEMPLATES = ["welcome", "safety", "maintenance"] as const;

/** Send DMs as the official account: to one person, or to everyone. */
export function OfficialPage({ me }: { me: StaffMe }) {
  const { t } = useT();
  const { data, error, reload } = useLoad<{ account: User | null; history: Sent[] }>("/staff/official");
  const [everyone, setEveryone] = useState(false);
  const [to, setTo] = useState("");
  const [content, setContent] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const canEveryone = me.rank === "owner" || me.rank === "admin";
  const name = data?.account?.display_name || me.instance_name;

  const send = async (e: React.FormEvent) => {
    e.preventDefault();
    if (everyone && !confirm(t("staff.official.confirm_everyone"))) return;
    setBusy(true);
    setStatus(null);
    try {
      const r = await api<{ recipients: number }>("POST", "/staff/official/messages", everyone ? { everyone: true, content } : { to, content });
      setStatus({ ok: true, text: t("staff.official.sent", { count: r.recipients }) });
      setContent("");
      setTimeout(reload, everyone ? 1500 : 0);
    } catch (err) {
      setStatus({ ok: false, text: errText(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="stack">
      <PageHeader title={t("staff.official.title")} sub={t("staff.official.sub")} />
      {error && <p className="error" role="alert">{error}</p>}
      <div className="official-grid">
        <form className="staff-card stack" onSubmit={send}>
          <h2>{t("staff.official.compose")}</h2>
          <div className="segmented" role="radiogroup" aria-label={t("staff.official.audience")}>
            <button type="button" role="radio" aria-checked={!everyone} className={!everyone ? "active" : ""} onClick={() => setEveryone(false)}>
              {t("staff.official.one_person")}
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={everyone}
              className={everyone ? "active" : ""}
              onClick={() => setEveryone(true)}
              disabled={!canEveryone}
              title={canEveryone ? undefined : t("staff.official.everyone_rank")}
            >
              <Users aria-hidden="true" /> {t("staff.official.everyone")}
            </button>
          </div>
          {!everyone && (
            <label>
              {t("staff.official.to")}
              <input value={to} onChange={(e) => setTo(e.target.value)} placeholder={t("staff.official.to_placeholder")} required />
            </label>
          )}
          <label>
            {t("staff.official.message")}
            <textarea rows={6} value={content} onChange={(e) => setContent(e.target.value)} maxLength={4000} required />
          </label>
          <div className="row wrap small">
            <span className="muted">{t("staff.official.templates")}</span>
            {TEMPLATES.map((k) => (
              <button type="button" key={k} className="link" onClick={() => setContent(t(`staff.official.template_${k}`, { name: me.instance_name }))}>
                {t(`staff.official.template_${k}_label`)}
              </button>
            ))}
          </div>
          {status && (
            <p className={status.ok ? "notice small" : "error small"} role={status.ok ? "status" : "alert"}>
              {status.text}
            </p>
          )}
          <div className="row end">
            <button className="primary" disabled={busy || !content.trim()}>
              <Send aria-hidden="true" /> {everyone ? t("staff.official.send_everyone") : t("staff.official.send")}
            </button>
          </div>
        </form>

        <div className="staff-card stack">
          <h2>{t("staff.official.preview")}</h2>
          <p className="muted small">{t("staff.official.preview_hint")}</p>
          <div className="official-preview">
            <div className="official-preview-head">
              <Avatar user={data?.account ?? null} size={40} />
              <div>
                <strong>{name}</strong> <span className="app-tag official-tag"><BadgeCheck aria-hidden="true" /> {t("staff.official.tag")}</span>
              </div>
            </div>
            <div className="official-preview-body">{content.trim() ? <Markdown text={content} /> : <span className="muted">{t("staff.official.preview_empty")}</span>}</div>
            <p className="official-notice small">{t("common.official.notice")}</p>
          </div>
        </div>
      </div>

      <section className="staff-card stack">
        <h2>{t("staff.official.history")}</h2>
        {data && data.history.length === 0 && <Empty>{t("staff.official.none")}</Empty>}
        {data && data.history.length > 0 && (
          <ul className="official-history">
            {data.history.map((h) => (
              <li key={h.id}>
                <div className="row wrap small">
                  <strong>{h.everyone ? t("staff.official.to_everyone", { count: h.delivered }) : `@${h.recipient ?? "?"}`}</strong>
                  <span className="muted">{t("staff.official.by", { name: h.sender ?? "?" })}</span>
                  <span className="muted">{formatDate(h.created_at)}</span>
                </div>
                <p className="official-history-text">{h.content}</p>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
