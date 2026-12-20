"use client";

import { useCallback, useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, type Server } from "@/lib/types";
import { Check, ChevronDown, ChevronRight, Copy, RefreshCw, Send, Trash2, Undo2, Upload } from "lucide-react";

type Hook = {
  id: string;
  name: string;
  url: string;
  channel_id: string | null;
  secret: string;
  events: string[];
  enabled: boolean;
  failures: number;
  disabled_reason: string | null;
};
type Delivery = {
  id: string;
  event: string;
  ok: boolean;
  status_code: number | null;
  attempts: number;
  error: string | null;
  duration_ms: number;
  payload?: string;
  response: string | null;
  created_at?: string;
};

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));
const eventKey = (e: string) => `common.outgoing.event_${e.toLowerCase()}`;

/** Server settings > Integrations: webhooks that send this server's events to another app. */
export function OutgoingWebhooks({ server }: { server: Server }) {
  const { t } = useT();
  const [hooks, setHooks] = useState<Hook[] | null>(null);
  const [events, setEvents] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const load = useCallback(() => {
    api<{ webhooks: Hook[]; events: string[] }>("GET", `/servers/${server.id}/outgoing-webhooks`)
      .then((r) => {
        setHooks(r.webhooks);
        setEvents(r.events);
      })
      .catch((e) => setError(errText(e)));
  }, [server.id]);
  useEffect(load, [load]);
  const replace = (h: Hook) => setHooks((cur) => (cur ?? []).map((x) => (x.id === h.id ? h : x)));
  return (
    <div className="stack">
      <div className="integration-intro">
        <Upload aria-hidden="true" />
        <div>
          <strong>{t("common.outgoing.title")}</strong>
          <p className="muted small">{t("common.outgoing.hint")}</p>
        </div>
        {!adding && (
          <button className="primary" onClick={() => setAdding(true)}>
            {t("common.outgoing.new")}
          </button>
        )}
      </div>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {adding && (
        <HookForm
          server={server}
          events={events}
          onCancel={() => setAdding(false)}
          onSaved={(h) => {
            setHooks((cur) => [...(cur ?? []), h]);
            setAdding(false);
            setOpen(h.id);
          }}
        />
      )}
      {hooks?.length === 0 && !adding && <p className="muted small">{t("common.outgoing.none")}</p>}
      <ul className="webhook-list">
        {hooks?.map((h) => (
          <li key={h.id} className={`webhook ${open === h.id ? "open" : ""}`}>
            <button className="webhook-head" onClick={() => setOpen(open === h.id ? null : h.id)} aria-expanded={open === h.id}>
              <span className={`outgoing-dot ${h.enabled ? (h.failures ? "warn" : "ok") : "off"}`} aria-hidden="true" />
              <span className="stack-tight">
                <strong className="truncate">{h.name}</strong>
                <span className="muted small truncate">
                  {h.enabled ? h.url : h.disabled_reason ?? t("common.outgoing.paused")}
                </span>
              </span>
              {open === h.id ? <ChevronDown aria-hidden="true" /> : <ChevronRight aria-hidden="true" />}
            </button>
            {open === h.id && (
              <HookDetails
                server={server}
                hook={h}
                events={events}
                onChange={replace}
                onDelete={() => setHooks((cur) => (cur ?? []).filter((x) => x.id !== h.id))}
              />
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

function ChannelPicker({ server, value, onChange }: { server: Server; value: string | null; onChange: (v: string | null) => void }) {
  const { t } = useT();
  const channels = server.channels.filter((c) => c.type !== ChannelType.CATEGORY);
  return (
    <select value={value ?? ""} onChange={(e) => onChange(e.target.value || null)}>
      <option value="">{t("common.outgoing.all_channels")}</option>
      {channels.map((c) => (
        <option key={c.id} value={c.id}>
          #{c.name}
        </option>
      ))}
    </select>
  );
}

function EventPicker({ events, value, onChange }: { events: string[]; value: string[]; onChange: (v: string[]) => void }) {
  const { t } = useT();
  return (
    <fieldset className="outgoing-events">
      <legend>{t("common.outgoing.events")}</legend>
      {events.map((e) => (
        <label key={e} className="check-row">
          <input type="checkbox" checked={value.includes(e)} onChange={(x) => onChange(x.target.checked ? [...value, e] : value.filter((v) => v !== e))} />
          <span>{t(eventKey(e))}</span>
          <code className="muted small">{e}</code>
        </label>
      ))}
    </fieldset>
  );
}

function HookForm({ server, events, onCancel, onSaved }: { server: Server; events: string[]; onCancel: () => void; onSaved: (h: Hook) => void }) {
  const { t } = useT();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [channel, setChannel] = useState<string | null>(null);
  const [picked, setPicked] = useState<string[]>(["MESSAGE_CREATE"]);
  const [error, setError] = useState("");
  const save = async () => {
    setError("");
    try {
      onSaved(await api<Hook>("POST", `/servers/${server.id}/outgoing-webhooks`, { name, url, channel_id: channel, events: picked }));
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="dev-card stack outgoing-form">
      <label>
        {t("common.outgoing.name")}
        <input value={name} maxLength={80} placeholder={t("common.outgoing.name_placeholder")} onChange={(e) => setName(e.target.value)} />
      </label>
      <label>
        {t("common.outgoing.url")}
        <input value={url} type="url" placeholder="https://example.com/phoenix" onChange={(e) => setUrl(e.target.value)} />
      </label>
      <label>
        {t("common.outgoing.channel")}
        <ChannelPicker server={server} value={channel} onChange={setChannel} />
      </label>
      <EventPicker events={events} value={picked} onChange={setPicked} />
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      <div className="row">
        <button onClick={onCancel}>{t("common.chat.cancel")}</button>
        <button className="primary" onClick={save} disabled={!url || picked.length === 0}>
          {t("common.outgoing.create")}
        </button>
      </div>
    </div>
  );
}

function HookDetails({
  server,
  hook,
  events,
  onChange,
  onDelete,
}: {
  server: Server;
  hook: Hook;
  events: string[];
  onChange: (h: Hook) => void;
  onDelete: () => void;
}) {
  const { t } = useT();
  const [name, setName] = useState(hook.name);
  const [url, setUrl] = useState(hook.url);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const [deliveries, setDeliveries] = useState<Delivery[] | null>(null);
  const [shown, setShown] = useState<string | null>(null);
  const [testing, setTesting] = useState<Delivery | null>(null);
  const loadDeliveries = useCallback(() => {
    api<Delivery[]>("GET", `/outgoing-webhooks/${hook.id}/deliveries`).then(setDeliveries).catch(() => {});
  }, [hook.id]);
  useEffect(loadDeliveries, [loadDeliveries]);
  const patch = async (body: Record<string, unknown>) => {
    setError("");
    try {
      onChange(await api<Hook>("PATCH", `/outgoing-webhooks/${hook.id}`, body));
    } catch (e) {
      setError(errText(e));
    }
  };
  const test = async () => {
    setError("");
    try {
      setTesting(await api<Delivery>("POST", `/outgoing-webhooks/${hook.id}/test`));
      loadDeliveries();
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <div className="webhook-body stack grow">
      {!hook.enabled && (
        <div className="notice warn">
          <span>{hook.disabled_reason ?? t("common.outgoing.paused")}</span>
          <button onClick={() => patch({ enabled: true })}>{t("common.outgoing.resume")}</button>
        </div>
      )}
      <label>
        {t("common.outgoing.name")}
        <input value={name} maxLength={80} onChange={(e) => setName(e.target.value)} onBlur={() => name !== hook.name && patch({ name })} />
      </label>
      <label>
        {t("common.outgoing.url")}
        <input value={url} type="url" onChange={(e) => setUrl(e.target.value)} onBlur={() => url !== hook.url && patch({ url })} />
      </label>
      <label>
        {t("common.outgoing.channel")}
        <ChannelPicker server={server} value={hook.channel_id} onChange={(v) => patch({ channel_id: v })} />
      </label>
      <EventPicker events={events} value={hook.events} onChange={(v) => v.length && patch({ events: v })} />
      <label>
        {t("common.outgoing.secret")}
        <div className="row">
          <input readOnly value={hook.secret} className="code grow" />
          <button
            onClick={() => {
              navigator.clipboard?.writeText(hook.secret).catch(() => {});
              setCopied(true);
              setTimeout(() => setCopied(false), 1500);
            }}
          >
            {copied ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />} {copied ? t("common.webhooks.copied") : t("developers.copy")}
          </button>
        </div>
        <small className="muted">{t("common.outgoing.secret_hint")}</small>
      </label>
      {error && (
        <p className="error small" role="alert">
          {error}
        </p>
      )}
      <div className="row wrap">
        <button onClick={test}>
          <Send aria-hidden="true" /> {t("common.outgoing.test")}
        </button>
        <button onClick={async () => confirm(t("common.outgoing.rotate_confirm")) && onChange(await api<Hook>("POST", `/outgoing-webhooks/${hook.id}/secret`))}>
          <RefreshCw aria-hidden="true" /> {t("common.outgoing.rotate")}
        </button>
        {hook.enabled && <button onClick={() => patch({ enabled: false })}>{t("common.outgoing.pause")}</button>}
        <button
          className="danger"
          onClick={async () => {
            if (!confirm(t("common.outgoing.delete_confirm", { name: hook.name }))) return;
            try {
              await api("DELETE", `/outgoing-webhooks/${hook.id}`);
              onDelete();
            } catch (e) {
              setError(errText(e));
            }
          }}
        >
          <Trash2 aria-hidden="true" /> {t("common.outgoing.delete")}
        </button>
      </div>
      {testing && (
        <p className={testing.ok ? "success small" : "error small"} role="status">
          {testing.ok ? t("common.outgoing.test_ok", { status: testing.status_code ?? 0, ms: testing.duration_ms }) : t("common.outgoing.test_failed", { error: testing.error ?? "" })}
        </p>
      )}
      <div className="stack-tight">
        <div className="row">
          <strong className="grow">{t("common.outgoing.deliveries")}</strong>
          <button onClick={loadDeliveries} aria-label={t("common.outgoing.refresh")}>
            <RefreshCw aria-hidden="true" />
          </button>
        </div>
        {deliveries?.length === 0 && <p className="muted small">{t("common.outgoing.no_deliveries")}</p>}
        <ul className="outgoing-deliveries">
          {deliveries?.map((d) => (
            <li key={d.id} className={d.ok ? "ok" : "bad"}>
              <button className="outgoing-delivery-head" onClick={() => setShown(shown === d.id ? null : d.id)} aria-expanded={shown === d.id}>
                <span className={`outgoing-dot ${d.ok ? "ok" : "off"}`} aria-hidden="true" />
                <code>{d.event}</code>
                <span className="muted small grow">{d.status_code ? `HTTP ${d.status_code}` : d.error}</span>
                <span className="muted small">{d.created_at ? new Date(d.created_at).toLocaleString() : ""}</span>
              </button>
              {shown === d.id && (
                <div className="stack-tight">
                  <p className="muted small">
                    {t("common.outgoing.attempts", { count: d.attempts })} · {d.duration_ms} ms
                  </p>
                  <pre className="code small">{pretty(d.payload)}</pre>
                  {d.response && <pre className="code small">{d.response}</pre>}
                  <div className="row">
                    <button
                      onClick={async () => {
                        try {
                          setTesting(await api<Delivery>("POST", `/outgoing-webhooks/${hook.id}/deliveries/${d.id}/redeliver`));
                          loadDeliveries();
                        } catch (e) {
                          setError(errText(e));
                        }
                      }}
                    >
                      <Undo2 aria-hidden="true" /> {t("common.outgoing.redeliver")}
                    </button>
                  </div>
                </div>
              )}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function pretty(s?: string) {
  if (!s) return "";
  try {
    return JSON.stringify(JSON.parse(s), null, 2);
  } catch {
    return s;
  }
}
