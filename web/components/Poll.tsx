"use client";

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import type { Channel, Message } from "@/lib/types";
import { Modal } from "./Modal";
import { EmojiPicker } from "./EmojiPicker";
import { CustomEmojiImg } from "./Markdown";
import { CUSTOM_EMOJI } from "@/lib/customEmoji";
import { Check, SmilePlus, X } from "lucide-react";

const DURATIONS = [1, 4, 8, 24, 72, 168, 336];

function useNow(ms = 30_000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(id);
  }, [ms]);
  return now;
}

function AnswerEmoji({ emoji }: { emoji?: string | null }) {
  if (!emoji) return null;
  const m = CUSTOM_EMOJI.exec(emoji);
  return <span className="poll-emoji">{m ? <CustomEmojiImg name={m[1]} id={m[2]} /> : emoji}</span>;
}

/** A poll inside a message: pick, vote, and see results. */
export function PollView({ message, canEnd }: { message: Message; canEnd: boolean }) {
  const { t } = useT();
  const poll = message.poll!;
  const now = useNow();
  const [picked, setPicked] = useState<number[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [showResults, setShowResults] = useState(false);
  const ends = new Date(poll.expires_at).getTime();
  const ended = ends <= now;
  const voted = poll.answers.some((a) => a.me);
  const results = ended || voted || showResults;
  const winner = Math.max(...poll.answers.map((a) => a.count));

  const send = async (ids: number[]) => {
    setBusy(true);
    setError("");
    try {
      await api("PUT", `/channels/${message.channel_id}/polls/${message.id}/answers/@me`, { answer_ids: ids });
      setPicked([]);
      setShowResults(false);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
    setBusy(false);
  };
  const end = () => api("POST", `/channels/${message.channel_id}/polls/${message.id}/expire`).catch((e) => setError(e instanceof ApiError ? e.message : String(e)));

  const left = (() => {
    if (ended) return t("common.poll.closed");
    const mins = Math.max(1, Math.round((ends - now) / 60_000));
    if (mins < 60) return t("common.poll.minutes_left", { count: mins });
    const hours = Math.round(mins / 60);
    if (hours < 48) return t("common.poll.hours_left", { count: hours });
    return t("common.poll.days_left", { count: Math.round(hours / 24) });
  })();

  const toggle = (id: number) => {
    if (results) return;
    if (poll.allow_multiselect) setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
    else setPicked((p) => (p[0] === id ? [] : [id]));
  };

  return (
    <div className="poll" role="group" aria-label={poll.question}>
      <p className="poll-question">{poll.question}</p>
      <p className="muted small">{poll.allow_multiselect ? t("common.poll.select_many") : t("common.poll.select_one")}</p>
      <ul className="poll-answers">
        {poll.answers.map((a) => {
          const pct = poll.total ? Math.round((a.count / poll.total) * 100) : 0;
          const chosen = results ? a.me : picked.includes(a.id);
          return (
            <li key={a.id}>
              <button
                className={`poll-answer ${chosen ? "chosen" : ""} ${results ? "results" : ""} ${ended && a.count === winner && winner > 0 ? "winner" : ""}`}
                onClick={() => toggle(a.id)}
                role={poll.allow_multiselect ? "checkbox" : "radio"}
                aria-checked={chosen}
              >
                {results && <span className="poll-bar" style={{ width: `${pct}%` }} aria-hidden="true" />}
                <AnswerEmoji emoji={a.emoji} />
                <span className="poll-text">{a.text}</span>
                {results ? (
                  <span className="poll-count">
                    {t("common.poll.votes", { count: a.count })} <strong>{pct}%</strong>
                  </span>
                ) : (
                  <span className={`poll-check ${poll.allow_multiselect ? "square" : ""}`} aria-hidden="true">
                    {chosen ? <Check /> : null}
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
      {error && <p className="error small">{error}</p>}
      <div className="poll-footer">
        <span className="muted small">
          {t("common.poll.votes", { count: poll.total })} · {left}
        </span>
        <span className="row">
          {!ended && !voted && (
            <button className="link small" onClick={() => setShowResults(!showResults)}>
              {showResults ? t("common.poll.go_back") : t("common.poll.show_results")}
            </button>
          )}
          {!ended && voted && (
            <button className="link small" onClick={() => send([])} disabled={busy}>
              {t("common.poll.remove_vote")}
            </button>
          )}
          {!ended && canEnd && (
            <button className="link small" onClick={end}>
              {t("common.poll.end")}
            </button>
          )}
          {!results && (
            <button className="primary small" disabled={!picked.length || busy} onClick={() => send(picked)}>
              {t("common.poll.vote")}
            </button>
          )}
        </span>
      </div>
    </div>
  );
}

/** Make a poll and send it to a channel. */
export function PollCreateModal({ channel, onClose }: { channel: Channel; onClose: () => void }) {
  const { t } = useT();
  const [question, setQuestion] = useState("");
  const [answers, setAnswers] = useState<{ text: string; emoji: string }[]>([
    { text: "", emoji: "" },
    { text: "", emoji: "" },
  ]);
  const [duration, setDuration] = useState(24);
  const [multi, setMulti] = useState(false);
  const [error, setError] = useState("");
  const [picker, setPicker] = useState<number | null>(null);
  const filled = answers.filter((a) => a.text.trim());

  const setAnswer = (i: number, patch: Partial<{ text: string; emoji: string }>) =>
    setAnswers((cur) => {
      const next = cur.map((a, j) => (j === i ? { ...a, ...patch } : a));
      // Keep one empty row at the end, up to 10.
      if (next.length < 10 && next[next.length - 1].text.trim()) next.push({ text: "", emoji: "" });
      return next;
    });

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api("POST", `/channels/${channel.id}/messages`, {
        poll: { question, answers: filled.map((a) => ({ text: a.text, emoji: a.emoji || undefined })), duration, allow_multiselect: multi },
      });
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
    }
  };

  return (
    <Modal title={t("common.poll.create")} onClose={onClose}>
      <form className="stack poll-form" onSubmit={submit}>
        <label>
          {t("common.poll.question")}
          <input value={question} onChange={(e) => setQuestion(e.target.value)} maxLength={300} placeholder={t("common.poll.question_placeholder")} autoFocus required />
        </label>
        <fieldset className="stack">
          <legend className="label-text">{t("common.poll.answers")}</legend>
          {answers.map((a, i) => (
            <div key={i} className="poll-answer-input">
              <button type="button" className="icon-button" onClick={() => setPicker(picker === i ? null : i)} aria-label={t("common.poll.pick_emoji")} title={t("common.poll.pick_emoji")}>
                {a.emoji ? <AnswerEmoji emoji={a.emoji} /> : <SmilePlus />}
              </button>
              <input value={a.text} maxLength={55} onChange={(e) => setAnswer(i, { text: e.target.value })} placeholder={t("common.poll.answer_placeholder")} aria-label={t("common.poll.answer_n", { n: i + 1 })} />
              {answers.length > 2 && (
                <button type="button" className="icon-button" onClick={() => setAnswers((cur) => cur.filter((_, j) => j !== i))} aria-label={t("common.poll.remove_answer")} title={t("common.poll.remove_answer")}>
                  <X />
                </button>
              )}
              {picker === i && (
                <EmojiPicker
                  className="poll-picker"
                  onClose={() => setPicker(null)}
                  onPick={(emoji) => {
                    setAnswer(i, { emoji });
                    setPicker(null);
                  }}
                />
              )}
            </div>
          ))}
        </fieldset>
        <div className="row wrap">
          <label>
            {t("common.poll.duration")}
            <select value={duration} onChange={(e) => setDuration(Number(e.target.value))}>
              {DURATIONS.map((h) => (
                <option key={h} value={h}>
                  {h < 24 ? t("common.poll.hours", { count: h }) : h < 168 ? t("common.poll.days", { count: h / 24 }) : t("common.poll.weeks", { count: h / 168 })}
                </option>
              ))}
            </select>
          </label>
          <label className="check">
            <input type="checkbox" checked={multi} onChange={(e) => setMulti(e.target.checked)} />
            {t("common.poll.multi")}
          </label>
        </div>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row end">
          <button type="button" onClick={onClose}>
            {t("common.actions.cancel")}
          </button>
          <button className="primary" disabled={!question.trim() || filled.length < 2}>
            {t("common.poll.post")}
          </button>
        </div>
      </form>
    </Modal>
  );
}
