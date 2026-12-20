"use client";

/* Server onboarding: questions that hand out roles, and requirements new members must meet
   (account age, a profile picture, 2FA) before they can talk. */

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, Perm, type Onboarding, type OnboardingPrompt, type OnboardingRequirement, type Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { ServerIcon } from "./Avatar";
import { Modal } from "./Modal";
import { ArrowDown, ArrowUp, Check, CircleCheck, CircleX, Plus, Trash2 } from "lucide-react";

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

export function openOnboarding(serverId: string) {
  window.dispatchEvent(new CustomEvent("phoenix:onboarding", { detail: serverId }));
}

export const onboardingPending = (server: Server) => !!server.onboarding?.enabled && server.member?.onboarded === false;

interface Mine {
  onboarding: Onboarding;
  onboarded: boolean;
  answers: Record<string, string[]>;
  requirements: OnboardingRequirement[];
}

/* ---------- The member's side ---------- */

export function OnboardingModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const { setView } = useApp();
  const [data, setData] = useState<Mine | null>(null);
  const [answers, setAnswers] = useState<Record<string, string[]>>({});
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const load = () =>
    api<Mine>("GET", `/servers/${server.id}/onboarding/@me`)
      .then((d) => {
        setData(d);
        setAnswers(d.answers ?? {});
      })
      .catch((e) => setError(errText(e)));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);

  const pick = (p: OnboardingPrompt, optionId: string) =>
    setAnswers((cur) => {
      const now = cur[p.id] ?? [];
      const on = now.includes(optionId);
      const next = p.single_select ? (on ? [] : [optionId]) : on ? now.filter((x) => x !== optionId) : [...now, optionId];
      return { ...cur, [p.id]: next };
    });

  const unmet = data?.requirements.filter((r) => !r.met) ?? [];
  const blocked = !data?.onboarded && unmet.length > 0;
  const missing = data?.onboarding.prompts.filter((p) => p.required && !(answers[p.id]?.length));

  const finish = async () => {
    setError("");
    setBusy(true);
    try {
      const res = await api<{ default_channel_id?: string | null }>("PUT", `/servers/${server.id}/members/@me/onboarding`, { answers });
      const first = !data?.onboarded;
      onClose();
      if (first && res.default_channel_id) setView({ kind: "server", serverId: server.id, channelId: res.default_channel_id });
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const reqText = (r: OnboardingRequirement) =>
    r.key === "account_age" ? t("common.onboarding.req_age", { count: r.value ?? 0 }) : r.key === "avatar" ? t("common.onboarding.req_avatar") : t("common.onboarding.req_mfa");
  const reqFix = (r: OnboardingRequirement) =>
    r.key === "account_age" ? t("common.onboarding.fix_age") : r.key === "avatar" ? t("common.onboarding.fix_avatar") : t("common.onboarding.fix_mfa");

  return (
    <Modal title={data?.onboarded ? t("common.onboarding.channels_roles") : t("common.onboarding.title", { name: server.name })} onClose={onClose}>
      <div className="stack onboarding">
        {!data && !error && <p className="muted">{t("common.onboarding.loading")}</p>}
        {data && !data.onboarded && (
          <div className="welcome-hero">
            <ServerIcon name={server.name} icon={server.icon_url} />
            <p>{t("common.onboarding.intro")}</p>
          </div>
        )}
        {data && data.requirements.length > 0 && !data.onboarded && (
          <section className="onboarding-reqs">
            <h3 className="small muted">{t("common.onboarding.requirements")}</h3>
            <ul>
              {data.requirements.map((r) => (
                <li key={r.key} className={r.met ? "met" : "unmet"}>
                  {r.met ? <CircleCheck aria-hidden="true" /> : <CircleX aria-hidden="true" />}
                  <span className="stack tight">
                    <span>{reqText(r)}</span>
                    {!r.met && <span className="muted small">{reqFix(r)}</span>}
                  </span>
                </li>
              ))}
            </ul>
            {blocked && (
              <button onClick={load} className="small-button">
                {t("common.onboarding.check_again")}
              </button>
            )}
          </section>
        )}
        {data?.onboarding.prompts.map((p) => (
          <section key={p.id} className="onboarding-prompt">
            <h3>
              {p.title}
              {p.required && <span className="required" aria-label={t("common.onboarding.required")}> *</span>}
            </h3>
            <p className="muted small">{p.single_select ? t("common.onboarding.pick_one") : t("common.onboarding.pick_any")}</p>
            <div className="onboarding-options">
              {p.options.map((o) => {
                const on = !!answers[p.id]?.includes(o.id);
                return (
                  <button key={o.id} className={`onboarding-option ${on ? "on" : ""}`} aria-pressed={on} onClick={() => pick(p, o.id)}>
                    {o.emoji && <span className="opt-emoji" aria-hidden="true">{o.emoji}</span>}
                    <span className="stack tight grow">
                      <strong>{o.title}</strong>
                      {o.description && <span className="muted small">{o.description}</span>}
                    </span>
                    {on && <Check aria-hidden="true" className="opt-check" />}
                  </button>
                );
              })}
            </div>
          </section>
        ))}
        {error && <p className="error" role="alert">{error}</p>}
        {data && (
          <div className="row end">
            <button onClick={onClose}>{data.onboarded ? t("common.chat.cancel") : t("common.community.later")}</button>
            <button className="primary" disabled={busy || blocked || !!missing?.length} onClick={finish} title={missing?.length ? t("common.onboarding.answer_required") : undefined}>
              {data.onboarded ? t("common.usettings.save") : t("common.onboarding.finish")}
            </button>
          </div>
        )}
      </div>
    </Modal>
  );
}

/* ---------- Server settings > Onboarding ---------- */

const blank = (): Onboarding => ({ enabled: false, requirements: { account_age_days: 0, require_avatar: false, require_2fa: false }, prompts: [], default_channel_id: null });

export function OnboardingTab({ server }: { server: Server }) {
  const { t } = useT();
  const [cfg, setCfg] = useState<Onboarding>(() => ({ ...blank(), ...(server.onboarding ?? {}) }));
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  // Onboarding can only hand out roles without moderator powers.
  const roles = server.roles.filter((r) => r.id !== server.id && (BigInt(r.permissions) & SAFE_MASK) === 0n).sort((a, b) => b.position - a.position);
  const channels = server.channels.filter((c) => c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT);
  const set = (patch: Partial<Onboarding>) => {
    setSaved(false);
    setCfg((c) => ({ ...c, ...patch }));
  };
  const setPrompt = (i: number, patch: Partial<OnboardingPrompt>) => set({ prompts: cfg.prompts.map((p, j) => (j === i ? { ...p, ...patch } : p)) });
  const move = (i: number, d: number) => {
    const next = [...cfg.prompts];
    const [p] = next.splice(i, 1);
    next.splice(i + d, 0, p);
    set({ prompts: next });
  };
  const save = async () => {
    setError("");
    try {
      const out = await api<Onboarding>("PUT", `/servers/${server.id}/onboarding`, cfg);
      setCfg(out);
      setSaved(true);
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="stack onboarding-admin">
      <p className="muted">{t("common.onboarding.admin_intro")}</p>
      <label className="check">
        <input type="checkbox" checked={cfg.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
        {t("common.onboarding.enable")}
      </label>

      <h3>{t("common.onboarding.requirements")}</h3>
      <p className="muted small">{t("common.onboarding.requirements_hint")}</p>
      <label>
        {t("common.onboarding.min_age")}
        <input
          type="number"
          min={0}
          max={365}
          value={cfg.requirements.account_age_days}
          onChange={(e) => set({ requirements: { ...cfg.requirements, account_age_days: Math.max(0, Math.min(365, Number(e.target.value) || 0)) } })}
        />
      </label>
      <label className="check">
        <input type="checkbox" checked={cfg.requirements.require_avatar} onChange={(e) => set({ requirements: { ...cfg.requirements, require_avatar: e.target.checked } })} />
        {t("common.onboarding.need_avatar")}
      </label>
      <label className="check">
        <input type="checkbox" checked={cfg.requirements.require_2fa} onChange={(e) => set({ requirements: { ...cfg.requirements, require_2fa: e.target.checked } })} />
        {t("common.onboarding.need_mfa")}
      </label>

      <label>
        {t("common.onboarding.landing")}
        <select value={cfg.default_channel_id ?? ""} onChange={(e) => set({ default_channel_id: e.target.value || null })}>
          <option value="">{t("common.onboarding.landing_none")}</option>
          {channels.map((c) => (
            <option key={c.id} value={c.id}>#{c.name}</option>
          ))}
        </select>
      </label>

      <h3>{t("common.onboarding.questions")}</h3>
      {cfg.prompts.length === 0 && <p className="muted small">{t("common.onboarding.no_questions")}</p>}
      {cfg.prompts.map((p, i) => (
        <fieldset key={p.id || i} className="onboarding-edit">
          <div className="row">
            <input className="grow" value={p.title} maxLength={100} placeholder={t("common.onboarding.question_placeholder")} onChange={(e) => setPrompt(i, { title: e.target.value })} />
            <button className="icon-button" disabled={i === 0} onClick={() => move(i, -1)} aria-label={t("common.onboarding.move_up")} title={t("common.onboarding.move_up")}><ArrowUp /></button>
            <button className="icon-button" disabled={i === cfg.prompts.length - 1} onClick={() => move(i, 1)} aria-label={t("common.onboarding.move_down")} title={t("common.onboarding.move_down")}><ArrowDown /></button>
            <button className="icon-button danger" onClick={() => set({ prompts: cfg.prompts.filter((_, j) => j !== i) })} aria-label={t("common.onboarding.remove_question")} title={t("common.onboarding.remove_question")}><Trash2 /></button>
          </div>
          <div className="row wrap">
            <label className="check">
              <input type="checkbox" checked={p.single_select} onChange={(e) => setPrompt(i, { single_select: e.target.checked })} />
              {t("common.onboarding.single")}
            </label>
            <label className="check">
              <input type="checkbox" checked={p.required} onChange={(e) => setPrompt(i, { required: e.target.checked })} />
              {t("common.onboarding.required")}
            </label>
          </div>
          {p.options.map((o, k) => {
            const setOpt = (patch: Partial<typeof o>) => setPrompt(i, { options: p.options.map((x, j) => (j === k ? { ...x, ...patch } : x)) });
            return (
              <div key={o.id || k} className="onboarding-edit-option">
                <div className="row">
                  <input className="emoji-input" value={o.emoji ?? ""} maxLength={8} placeholder="🙂" onChange={(e) => setOpt({ emoji: e.target.value })} aria-label={t("common.onboarding.emoji")} />
                  <input className="grow" value={o.title} maxLength={50} placeholder={t("common.onboarding.answer_placeholder")} onChange={(e) => setOpt({ title: e.target.value })} />
                  <button className="icon-button danger" onClick={() => setPrompt(i, { options: p.options.filter((_, j) => j !== k) })} aria-label={t("common.onboarding.remove_answer")} title={t("common.onboarding.remove_answer")}><Trash2 /></button>
                </div>
                <input value={o.description ?? ""} maxLength={100} placeholder={t("common.onboarding.description_placeholder")} onChange={(e) => setOpt({ description: e.target.value })} />
                <div className="role-chips" role="group" aria-label={t("common.onboarding.gives_roles")}>
                  <span className="muted small">{t("common.onboarding.gives_roles")}</span>
                  {roles.length === 0 && <span className="muted small">{t("common.onboarding.no_roles")}</span>}
                  {roles.map((r) => {
                    const on = o.role_ids.includes(r.id);
                    return (
                      <button
                        key={r.id}
                        className={`role-chip ${on ? "on" : ""}`}
                        aria-pressed={on}
                        style={{ ["--role" as string]: r.color ? `#${r.color.toString(16).padStart(6, "0")}` : undefined }}
                        onClick={() => setOpt({ role_ids: on ? o.role_ids.filter((x) => x !== r.id) : [...o.role_ids, r.id] })}
                      >
                        {r.name}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
          {p.options.length < 12 && (
            <button className="small-button" onClick={() => setPrompt(i, { options: [...p.options, { id: "", title: "", role_ids: [] }] })}>
              <Plus aria-hidden="true" /> {t("common.onboarding.add_answer")}
            </button>
          )}
        </fieldset>
      ))}
      {cfg.prompts.length < 15 && (
        <button onClick={() => set({ prompts: [...cfg.prompts, { id: "", title: "", single_select: false, required: false, options: [{ id: "", title: "", role_ids: [] }] }] })}>
          <Plus aria-hidden="true" /> {t("common.onboarding.add_question")}
        </button>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      <div className="row end">
        {saved && <span className="muted small">{t("common.onboarding.saved")}</span>}
        <button className="primary" onClick={save}>{t("common.usettings.save")}</button>
      </div>
    </div>
  );
}

/** Permissions that make a role a moderator role (kept in step with the server's ELEVATED set). */
const SAFE_MASK =
  Perm.ADMINISTRATOR | Perm.KICK_MEMBERS | Perm.BAN_MEMBERS | Perm.MANAGE_CHANNELS | Perm.MANAGE_SERVER | Perm.MANAGE_MESSAGES | Perm.MANAGE_ROLES | Perm.MANAGE_WEBHOOKS | Perm.MANAGE_EXPRESSIONS | Perm.MODERATE_MEMBERS | Perm.MANAGE_THREADS;
