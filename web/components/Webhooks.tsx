"use client";

import { useCallback, useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { uploadMedia } from "@/lib/settings";
import { ChannelType, type Channel, type Server, type User, type Webhook } from "@/lib/types";
import { Avatar } from "./Avatar";
import { Modal } from "./Modal";
import { useApp } from "./AppContext";
import { has, Perm } from "@/lib/types";
import { Check, ChevronDown, ChevronRight, Copy, RefreshCw, Trash2, Rss, Webhook as WebhookIcon } from "lucide-react";

const asUser = (h: Webhook) => ({ id: h.id, username: h.name, display_name: null, avatar_url: h.avatar_url, bot: true }) as unknown as User;
const postable = (c: Channel) => c.type === ChannelType.TEXT || c.type === ChannelType.ANNOUNCEMENT;

/** Server or channel settings > Integrations: webhooks that let other apps post here. */
export function WebhooksTab({ server, channel }: { server: Server; channel?: Channel }) {
  const { t } = useT();
  const [hooks, setHooks] = useState<Webhook[] | null>(null);
  const [error, setError] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const load = useCallback(() => {
    api<Webhook[]>("GET", channel ? `/channels/${channel.id}/webhooks` : `/servers/${server.id}/webhooks`)
      .then(setHooks)
      .catch((e) => setError(e instanceof ApiError ? e.message : String(e)));
  }, [server.id, channel]);
  useEffect(load, [load]);
  useEffect(() => {
    const on = (e: Event) => {
      const { t, d } = (e as CustomEvent<{ t: string; d: { guild_id: string } }>).detail;
      if (t === "WEBHOOKS_UPDATE" && d.guild_id === server.id) load();
    };
    window.addEventListener("phoenix:event", on);
    return () => window.removeEventListener("phoenix:event", on);
  }, [server.id, load]);
  const channels = server.channels.filter(postable);
  const create = async () => {
    setError("");
    const target = channel ?? channels[0];
    if (!target) return setError(t("common.webhooks.no_channel"));
    try {
      const n = (hooks?.length ?? 0) + 1;
      const w = await api<Webhook>("POST", `/channels/${target.id}/webhooks`, { name: t("common.webhooks.default_name", { n }) });
      setHooks((cur) => [...(cur ?? []), w]);
      setOpen(w.id);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  return (
    <div className="stack">
      <div className="integration-intro">
        <WebhookIcon aria-hidden="true" />
        <div>
          <strong>{t("common.webhooks.title")}</strong>
          <p className="muted small">{t("common.webhooks.hint")}</p>
        </div>
        <button className="primary" onClick={create}>
          {t("common.webhooks.new")}
        </button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {hooks?.length === 0 && (
        <div className="empty-state">
          <WebhookIcon aria-hidden="true" />
          <p>{t("common.webhooks.none")}</p>
        </div>
      )}
      <ul className="webhook-list">
        {hooks?.map((w) => (
          <WebhookItem
            key={w.id}
            hook={w}
            channels={channels}
            open={open === w.id}
            onToggle={() => setOpen(open === w.id ? null : w.id)}
            onChange={(n) => setHooks((cur) => (cur ?? []).map((x) => (x.id === n.id ? n : x)).filter((x) => !channel || x.channel_id === channel.id))}
            onDelete={() => setHooks((cur) => (cur ?? []).filter((x) => x.id !== w.id))}
          />
        ))}
      </ul>
    </div>
  );
}

function WebhookItem({
  hook,
  channels,
  open,
  onToggle,
  onChange,
  onDelete,
}: {
  hook: Webhook;
  channels: Channel[];
  open: boolean;
  onToggle: () => void;
  onChange: (w: Webhook) => void;
  onDelete: () => void;
}) {
  const { t } = useT();
  const [name, setName] = useState(hook.name);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  useEffect(() => setName(hook.name), [hook.name]);
  const patch = async (body: Record<string, unknown>) => {
    setError("");
    try {
      onChange(await api<Webhook>("PATCH", `/webhooks/${hook.id}`, body));
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  const fullUrl = hook.url ? `${location.origin}${hook.url}` : "";
  const channel = channels.find((c) => c.id === hook.channel_id);
  return (
    <li className={`webhook ${open ? "open" : ""}`}>
      <button className="webhook-head" onClick={onToggle} aria-expanded={open}>
        <Avatar user={asUser(hook)} size={36} />
        <span className="stack-tight">
          <strong className="truncate">{hook.name}</strong>
          <span className="muted small truncate">
            {hook.type === 2 && hook.source_channel
              ? `${t("common.follow.follows", { channel: hook.source_channel.name, server: hook.source_guild?.name ?? "?" })} · `
              : ""}
            {t("common.webhooks.posts_in", { channel: channel?.name ?? "?" })}
            {hook.user ? ` · ${t("common.webhooks.made_by", { name: hook.user.display_name || hook.user.username })}` : ""}
          </span>
        </span>
        {open ? <ChevronDown aria-hidden="true" /> : <ChevronRight aria-hidden="true" />}
      </button>
      {open && (
        <div className="webhook-body">
          <label className="button-like avatar-upload" title={t("common.webhooks.avatar")}>
            <Avatar user={asUser(hook)} size={72} />
            <span className="small">{t("common.webhooks.change_avatar")}</span>
            <input
              type="file"
              accept="image/png,image/jpeg,image/gif,image/webp"
              hidden
              onChange={async (e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (!f) return;
                try {
                  await patch({ avatar_url: await uploadMedia(f) });
                } catch (err) {
                  setError(String((err as Error).message ?? err));
                }
              }}
            />
          </label>
          <div className="stack grow">
            <label>
              {t("common.webhooks.name")}
              <input value={name} maxLength={80} onChange={(e) => setName(e.target.value)} onBlur={() => name !== hook.name && patch({ name })} />
            </label>
            <label>
              {t("common.webhooks.channel")}
              <select value={hook.channel_id} onChange={(e) => patch({ channel_id: e.target.value })}>
                {channels.map((c) => (
                  <option key={c.id} value={c.id}>
                    #{c.name}
                  </option>
                ))}
              </select>
            </label>
            {error && <p className="error small" role="alert">{error}</p>}
            <div className="row wrap">
              {hook.type !== 2 && <>
              <button
                onClick={() => {
                  navigator.clipboard?.writeText(fullUrl).catch(() => {});
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                }}
              >
                {copied ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />} {copied ? t("common.webhooks.copied") : t("common.webhooks.copy_url")}
              </button>
              <button onClick={() => confirm(t("common.webhooks.reset_confirm")) && patch({ reset_token: true })}>
                <RefreshCw aria-hidden="true" /> {t("common.webhooks.reset")}
              </button>
              </>}
              <button
                className="danger"
                onClick={async () => {
                  if (!confirm(t("common.webhooks.delete_confirm", { name: hook.name }))) return;
                  try {
                    await api("DELETE", `/webhooks/${hook.id}`);
                    onDelete();
                  } catch (e) {
                    setError(e instanceof ApiError ? e.message : String(e));
                  }
                }}
              >
                <Trash2 aria-hidden="true" /> {t("common.webhooks.delete")}
              </button>
            </div>
            <p className="muted small">{t(hook.type === 2 ? "common.follow.hint" : "common.webhooks.compat")}</p>
          </div>
        </div>
      )}
    </li>
  );
}

/** Header button on announcement channels: copy its published posts into a channel you manage. */
export function FollowButton({ channel }: { channel: Channel }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button className="icon-button" onClick={() => setOpen(true)} title={t("common.follow.button")} aria-label={t("common.follow.button")}>
        <Rss />
      </button>
      {open && <FollowModal channel={channel} onClose={() => setOpen(false)} />}
    </>
  );
}

function FollowModal({ channel, onClose }: { channel: Channel; onClose: () => void }) {
  const { t } = useT();
  const { state } = useApp();
  const servers = Object.values(state.servers).filter((s) => has(s.permissions, Perm.MANAGE_WEBHOOKS) && s.channels.some(postable));
  const [serverId, setServerId] = useState(servers[0]?.id ?? "");
  const server = servers.find((s) => s.id === serverId);
  const targets = (server?.channels ?? []).filter((c) => postable(c) && c.id !== channel.id);
  const [target, setTarget] = useState("");
  const [error, setError] = useState("");
  const [done, setDone] = useState(false);
  useEffect(() => setTarget(targets[0]?.id ?? ""), [serverId]); // eslint-disable-line react-hooks/exhaustive-deps
  const follow = async () => {
    setError("");
    try {
      await api("POST", `/channels/${channel.id}/followers`, { webhook_channel_id: target });
      setDone(true);
    } catch (e) {
      setError(e instanceof ApiError ? e.message : String(e));
    }
  };
  return (
    <Modal title={t("common.follow.title", { channel: channel.name ?? "" })} onClose={onClose}>
      <div className="stack">
        <p className="muted">{t("common.follow.intro")}</p>
        {servers.length === 0 ? (
          <p className="muted">{t("common.follow.no_servers")}</p>
        ) : done ? (
          <p>{t("common.follow.done", { channel: targets.find((c) => c.id === target)?.name ?? "" })}</p>
        ) : (
          <>
            <label>
              {t("common.follow.server")}
              <select value={serverId} onChange={(e) => setServerId(e.target.value)}>
                {servers.map((s) => (
                  <option key={s.id} value={s.id}>{s.name}</option>
                ))}
              </select>
            </label>
            <label>
              {t("common.follow.channel")}
              <select value={target} onChange={(e) => setTarget(e.target.value)}>
                {targets.map((c) => (
                  <option key={c.id} value={c.id}>#{c.name}</option>
                ))}
              </select>
            </label>
          </>
        )}
        {error && <p className="error" role="alert">{error}</p>}
        <div className="row end">
          <button onClick={onClose}>{t(done ? "common.follow.close" : "common.chat.cancel")}</button>
          {!done && servers.length > 0 && (
            <button className="primary" disabled={!target} onClick={follow}>
              {t("common.follow.follow")}
            </button>
          )}
        </div>
      </div>
    </Modal>
  );
}
