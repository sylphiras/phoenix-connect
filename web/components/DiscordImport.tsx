"use client";

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { Id, Server } from "@/lib/types";
import { hexColor } from "@/lib/settings";
import { useApp } from "./AppContext";
import { Modal } from "./Modal";
import { Bot, FolderTree, Hash, Megaphone, MessagesSquare, Volume2, Radio, Image as ImageIcon } from "lucide-react";

type Preview = {
  kind: "template" | "bot";
  id: string;
  name: string;
  description: string | null;
  verification_level: number;
  roles: { name: string; color: number }[];
  channels: { id: string; type: number; name: string; parent_id: string | null }[];
  emojis: number;
  skipped: { roles: number; member_permissions: number; channels: number; over_limit: number };
};
type BotInfo = { bot: { id: string; username: string }; guilds: { id: string; name: string }[]; invite_url: string };
export type ImportJob = {
  id: Id;
  server_id: Id;
  source: "template" | "bot";
  source_name: string;
  status: "running" | "done" | "failed" | "cancelled";
  error: string | null;
  progress: {
    stage: string;
    channels_done: number;
    channels_total: number;
    current_channel: string | null;
    messages: number;
    files: number;
    files_skipped: number;
    emojis: number;
    channels_no_access: number;
    no_content: boolean;
  } | null;
};

type Step = "choose" | "template" | "bot" | "preview" | "progress";

/** Bring a server over from Discord: from a template link, or with a migration bot. */
export function DiscordImport({ onClose }: { onClose: () => void }) {
  const { t } = useT();
  const { setView } = useApp();
  const [step, setStep] = useState<Step>("choose");
  const [link, setLink] = useState("");
  const [token, setToken] = useState("");
  const [bot, setBot] = useState<BotInfo | null>(null);
  const [guild, setGuild] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [name, setName] = useState("");
  const [emojis, setEmojis] = useState(true);
  const [messages, setMessages] = useState(true);
  const [files, setFiles] = useState(true);
  const [perChannel, setPerChannel] = useState(1000);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [job, setJob] = useState<ImportJob | null>(null);
  const [serverId, setServerId] = useState<Id | null>(null);

  const run = async <T,>(fn: () => Promise<T>) => {
    setBusy(true);
    setError("");
    try {
      return await fn();
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const source = () => (bot ? { bot_token: token, guild_id: guild } : { template: link });

  const checkBot = (e: React.FormEvent) => {
    e.preventDefault();
    run(async () => {
      const info = await api<BotInfo>("POST", "/discord-import/bot", { bot_token: token });
      setBot(info);
      if (info.guilds.length === 1) setGuild(info.guilds[0].id);
    });
  };

  const loadPreview = (e?: React.FormEvent) => {
    e?.preventDefault();
    run(async () => {
      const p = await api<Preview>("POST", "/discord-import/preview", source());
      setPreview(p);
      setName(p.name);
      setStep("preview");
    });
  };

  const start = () =>
    run(async () => {
      const body = { ...source(), name, emojis, messages, attachments: files, messages_per_channel: perChannel };
      const r = await api<{ server: Server; import: ImportJob }>("POST", "/discord-import", body);
      setServerId(r.server.id);
      if (r.import.status === "running") {
        setJob(r.import);
        setStep("progress");
      } else {
        setView({ kind: "server", serverId: r.server.id });
        onClose();
      }
    });

  // Follow the background copy.
  useEffect(() => {
    if (step !== "progress" || !serverId || job?.status !== "running") return;
    const timer = setInterval(async () => {
      const list = await api<ImportJob[]>("GET", `/servers/${serverId}/imports`).catch(() => null);
      const latest = list?.find((j) => j.id === job.id);
      if (latest) setJob(latest);
    }, 1500);
    return () => clearInterval(timer);
  }, [step, serverId, job?.id, job?.status]);

  const open = () => {
    if (serverId) setView({ kind: "server", serverId });
    onClose();
  };

  return (
    <Modal title={t("common.import.title")} onClose={onClose}>
      <div className="discord-import stack">
        {step === "choose" && (
          <>
            <p className="muted">{t("common.import.hint")}</p>
            <button className="import-choice" onClick={() => setStep("template")}>
              <FolderTree aria-hidden="true" />
              <span>
                <strong>{t("common.import.template_title")}</strong>
                <span className="muted">{t("common.import.template_hint")}</span>
              </span>
            </button>
            <button className="import-choice" onClick={() => setStep("bot")}>
              <Bot aria-hidden="true" />
              <span>
                <strong>{t("common.import.bot_title")}</strong>
                <span className="muted">{t("common.import.bot_hint")}</span>
              </span>
            </button>
          </>
        )}

        {step === "template" && (
          <form className="stack" onSubmit={loadPreview}>
            <ol className="import-steps">
              <li>{t("common.import.template_step1")}</li>
              <li>{t("common.import.template_step2")}</li>
            </ol>
            <label>
              {t("common.import.template_link")}
              <input value={link} onChange={(e) => setLink(e.target.value)} placeholder="https://discord.new/AbCdEf123456" required autoFocus />
            </label>
            <div className="row">
              <button type="button" onClick={() => setStep("choose")}>{t("common.import.back")}</button>
              <span className="grow" />
              <button className="primary" type="submit" disabled={busy}>{t("common.import.next")}</button>
            </div>
          </form>
        )}

        {step === "bot" && (
          <div className="stack">
            <ol className="import-steps">
              <li>
                {t("common.import.bot_step1")}{" "}
                <a href="https://discord.com/developers/applications" target="_blank" rel="noreferrer noopener">discord.com/developers/applications</a>
              </li>
              <li>{t("common.import.bot_step2")}</li>
              <li>{t("common.import.bot_step3")}</li>
            </ol>
            <form className="row" onSubmit={checkBot}>
              <input
                type="password"
                value={token}
                onChange={(e) => {
                  setToken(e.target.value);
                  setBot(null);
                }}
                placeholder={t("common.import.token")}
                aria-label={t("common.import.token")}
                autoComplete="off"
                required
                autoFocus
              />
              <button type="submit" disabled={busy}>{t("common.import.check")}</button>
            </form>
            <p className="muted small">{t("common.import.token_note")}</p>
            {bot && (
              <div className="stack">
                <p>{t("common.import.bot_ok", { name: bot.bot.username })}</p>
                {bot.guilds.length > 0 ? (
                  <label>
                    {t("common.import.pick_server")}
                    <select value={guild} onChange={(e) => setGuild(e.target.value)}>
                      <option value="" disabled>{t("common.import.pick_server")}</option>
                      {bot.guilds.map((g) => (
                        <option key={g.id} value={g.id}>{g.name}</option>
                      ))}
                    </select>
                  </label>
                ) : (
                  <p className="muted">{t("common.import.no_servers")}</p>
                )}
                <p className="small">
                  <a href={bot.invite_url} target="_blank" rel="noreferrer noopener">{t("common.import.add_bot")}</a>
                  {" · "}
                  <button className="link" type="button" onClick={(e) => checkBot(e as unknown as React.FormEvent)}>{t("common.import.refresh")}</button>
                </p>
              </div>
            )}
            <div className="row">
              <button type="button" onClick={() => { setBot(null); setStep("choose"); }}>{t("common.import.back")}</button>
              <span className="grow" />
              <button className="primary" disabled={busy || !bot || !guild} onClick={() => loadPreview()}>{t("common.import.next")}</button>
            </div>
          </div>
        )}

        {step === "preview" && preview && (
          <div className="stack">
            <label>
              {t("common.server.name")}
              <input value={name} onChange={(e) => setName(e.target.value)} minLength={2} maxLength={100} />
            </label>
            <div className="import-preview">
              <section>
                <h4>{t("common.import.channels", { count: preview.channels.length })}</h4>
                <ul className="import-tree">
                  {preview.channels.filter((c) => c.type === 4 || !c.parent_id || !preview.channels.some((p) => p.id === c.parent_id)).map((c) =>
                    c.type === 4 ? (
                      <li key={c.id}>
                        <span className="import-cat">{c.name}</span>
                        <ul>
                          {preview.channels.filter((x) => x.parent_id === c.id).map((x) => (
                            <li key={x.id}><ChannelIcon type={x.type} /> {x.name}</li>
                          ))}
                        </ul>
                      </li>
                    ) : (
                      <li key={c.id}><ChannelIcon type={c.type} /> {c.name}</li>
                    ),
                  )}
                </ul>
              </section>
              <section>
                <h4>{t("common.import.roles", { count: preview.roles.length })}</h4>
                <ul className="import-roles">
                  {preview.roles.map((r, i) => (
                    <li key={i}><span className="role-dot" style={{ background: r.color ? hexColor(r.color) : "var(--muted)" }} /> {r.name}</li>
                  ))}
                </ul>
                {preview.kind === "bot" && <h4>{t("common.import.emojis", { count: preview.emojis })}</h4>}
              </section>
            </div>
            <Skipped p={preview} />
            {preview.kind === "bot" ? (
              <fieldset className="stack tight">
                <legend>{t("common.import.also_copy")}</legend>
                <label className="check"><input type="checkbox" checked={emojis} onChange={(e) => setEmojis(e.target.checked)} /> {t("common.import.opt_emojis")}</label>
                <label className="check"><input type="checkbox" checked={messages} onChange={(e) => setMessages(e.target.checked)} /> {t("common.import.opt_messages")}</label>
                {messages && (
                  <>
                    <label className="check"><input type="checkbox" checked={files} onChange={(e) => setFiles(e.target.checked)} /> {t("common.import.opt_files")}</label>
                    <label>
                      {t("common.import.per_channel")}
                      <select value={perChannel} onChange={(e) => setPerChannel(Number(e.target.value))}>
                        {[100, 1000, 5000, 10000].map((n) => (
                          <option key={n} value={n}>{t("common.import.newest", { count: n })}</option>
                        ))}
                      </select>
                    </label>
                  </>
                )}
              </fieldset>
            ) : (
              <p className="muted small">{t("common.import.template_only")}</p>
            )}
            <div className="row">
              <button type="button" onClick={() => setStep(preview.kind === "bot" ? "bot" : "template")}>{t("common.import.back")}</button>
              <span className="grow" />
              <button className="primary" disabled={busy || name.trim().length < 2} onClick={start}>{busy ? t("common.import.creating") : t("common.import.start")}</button>
            </div>
          </div>
        )}

        {step === "progress" && job && <Progress job={job} onOpen={open} />}

        {error && <p className="error" role="alert">{error}</p>}
      </div>
    </Modal>
  );
}

function ChannelIcon({ type }: { type: number }) {
  const Icon = type === 2 ? Volume2 : type === 5 ? Megaphone : type === 13 ? Radio : type === 15 ? MessagesSquare : type === 16 ? ImageIcon : Hash;
  return <Icon className="import-icon" aria-hidden="true" />;
}

function Skipped({ p }: { p: Preview }) {
  const { t } = useT();
  const notes = [
    p.skipped.roles > 0 && t("common.import.skip_roles", { count: p.skipped.roles }),
    p.skipped.member_permissions > 0 && t("common.import.skip_member_perms", { count: p.skipped.member_permissions }),
    p.skipped.channels > 0 && t("common.import.skip_channels", { count: p.skipped.channels }),
    p.skipped.over_limit > 0 && t("common.import.skip_limit", { count: p.skipped.over_limit }),
  ].filter(Boolean);
  if (!notes.length) return null;
  return (
    <div className="import-skipped">
      <strong>{t("common.import.skipped")}</strong>
      <ul>{notes.map((n, i) => <li key={i}>{n}</li>)}</ul>
    </div>
  );
}

/** How a migration bot import is going. */
export function Progress({ job, onOpen, onCancel }: { job: ImportJob; onOpen?: () => void; onCancel?: () => void }) {
  const { t } = useT();
  const p = job.progress;
  const cancel = () => {
    api("POST", `/servers/${job.server_id}/imports/${job.id}/cancel`).then(onCancel).catch(() => {});
  };
  const pct = p && p.channels_total ? Math.round((p.channels_done / p.channels_total) * 100) : job.status === "running" ? 0 : 100;
  return (
    <div className="import-progress stack" aria-live="polite">
      <strong>{t(`common.import.status_${job.status}`, { name: job.source_name })}</strong>
      {job.status === "running" && (
        <>
          <progress max={100} value={pct} />
          <span className="muted">
            {p?.stage === "emojis" ? t("common.import.stage_emojis") : p?.current_channel ? t("common.import.stage_channel", { name: p.current_channel }) : t("common.import.stage_starting")}
          </span>
        </>
      )}
      {p && (
        <ul className="import-counts">
          <li>{t("common.import.count_messages", { count: p.messages })}</li>
          <li>{t("common.import.count_files", { count: p.files })}</li>
          <li>{t("common.import.count_emojis", { count: p.emojis })}</li>
        </ul>
      )}
      {p?.no_content && <p className="warning">{t("common.import.warn_content")}</p>}
      {p && p.channels_no_access > 0 && <p className="warning">{t("common.import.warn_access", { count: p.channels_no_access })}</p>}
      {p && p.files_skipped > 0 && <p className="muted small">{t("common.import.warn_files", { count: p.files_skipped })}</p>}
      {job.error && <p className="error">{job.error}</p>}
      {job.status === "running" && <p className="muted small">{t("common.import.keep_going")}</p>}
      <div className="row">
        {job.status === "running" && <button className="danger" onClick={cancel}>{t("common.import.cancel")}</button>}
        <span className="grow" />
        {onOpen && <button className="primary" onClick={onOpen}>{t("common.import.open")}</button>}
      </div>
    </div>
  );
}
