"use client";

import { useEffect, useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { ChannelType, EventStatus, EventType, has, Perm, type ScheduledEvent, type Server } from "@/lib/types";
import { useApp } from "./AppContext";
import { Modal } from "./Modal";
import { CalendarDays, Check, CircleDot, MapPin, Radio, Star, Volume2, X } from "lucide-react";

const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

function when(iso: string) {
  return new Date(iso).toLocaleString(undefined, { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}

/** For <input type="datetime-local">, in the viewer's time zone. */
function toLocalInput(d: Date) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function useEvents(server: Server) {
  const { state, dispatch } = useApp();
  useEffect(() => {
    if (state.events[server.id]) return;
    api<ScheduledEvent[]>("GET", `/servers/${server.id}/events`)
      .then((events) => dispatch({ type: "events", serverId: server.id, events }))
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [server.id]);
  return state.events[server.id];
}

/** "N Events" at the top of the channel list. */
export function EventsButton({ server }: { server: Server }) {
  const { t } = useT();
  const events = useEvents(server);
  const [open, setOpen] = useState(false);
  const live = events?.find((e) => e.status === EventStatus.ACTIVE);
  return (
    <>
      <button className={`channel events-button ${live ? "live" : ""}`} onClick={() => setOpen(true)}>
        <span className="channel-icon" aria-hidden="true">
          <CalendarDays />
        </span>
        <span className="truncate">{live ? t("common.events.live_now", { name: live.name }) : t("common.events.count", { count: events?.length ?? 0 })}</span>
      </button>
      {open && <EventsModal server={server} onClose={() => setOpen(false)} />}
    </>
  );
}

function EventsModal({ server, onClose }: { server: Server; onClose: () => void }) {
  const { t } = useT();
  const events = useEvents(server);
  const [creating, setCreating] = useState<ScheduledEvent | "new" | null>(null);
  const canCreate = has(server.permissions, Perm.CREATE_EVENTS) || has(server.permissions, Perm.MANAGE_EVENTS);
  if (creating) {
    return <EventForm server={server} event={creating === "new" ? undefined : creating} onClose={() => setCreating(null)} />;
  }
  return (
    <Modal title={t("common.events.title")} onClose={onClose}>
      <div className="stack">
        {canCreate && (
          <button className="primary" onClick={() => setCreating("new")}>
            {t("common.events.create")}
          </button>
        )}
        <ul className="event-list">
          {events?.map((e) => (
            <EventCard key={e.id} server={server} event={e} onEdit={() => setCreating(e)} />
          ))}
          {events?.length === 0 && <li className="muted empty">{t("common.events.none")}</li>}
        </ul>
      </div>
    </Modal>
  );
}

function EventCard({ server, event: e, onEdit }: { server: Server; event: ScheduledEvent; onEdit: () => void }) {
  const { t } = useT();
  const { state, setView } = useApp();
  const [error, setError] = useState("");
  const channel = e.channel_id ? server.channels.find((c) => c.id === e.channel_id) : undefined;
  const manager = has(server.permissions, Perm.MANAGE_EVENTS) || (e.creator_id === state.me?.id && has(server.permissions, Perm.CREATE_EVENTS));
  const live = e.status === EventStatus.ACTIVE;
  const act = (p: Promise<unknown>) => p.catch((err) => setError(errText(err)));
  return (
    <li className={`event-card ${live ? "live" : ""}`}>
      <div className="row">
        <span className={`event-when ${live ? "live" : ""}`}>{live ? <><CircleDot className="live-dot" /> {t("common.events.live")}</> : when(e.start_at)}</span>
        {e.recurrence > 0 && <span className="tag-chip">{t(`common.events.repeat_${e.recurrence}`)}</span>}
      </div>
      <strong className="event-name">{e.name}</strong>
      {e.description && <p className="muted small event-desc">{e.description}</p>}
      <span className="muted small">
        {e.entity_type === EventType.EXTERNAL ? <><MapPin /> {e.location}</> : <>{e.entity_type === EventType.STAGE ? <Radio /> : <Volume2 />} {channel?.name ?? "?"}</>} ·{" "}
        {t("common.events.interested_count", { count: e.user_count })}
      </span>
      <div className="row wrap">
        <button
          className={e.me ? "on" : ""}
          aria-pressed={!!e.me}
          onClick={() => act(api(e.me ? "DELETE" : "PUT", `/servers/${server.id}/events/${e.id}/users/@me`))}
        >
          {e.me ? <Check /> : <Star />}{" "}
          {t("common.events.interested")}
        </button>
        {live && channel && (
          <button className="primary" onClick={() => setView({ kind: "server", serverId: server.id, channelId: channel.id })}>
            {t("common.events.join")}
          </button>
        )}
        {manager && e.status === EventStatus.SCHEDULED && (
          <button onClick={() => act(api("PATCH", `/servers/${server.id}/events/${e.id}`, { status: EventStatus.ACTIVE }))}>{t("common.events.start")}</button>
        )}
        {manager && live && (
          <button onClick={() => act(api("PATCH", `/servers/${server.id}/events/${e.id}`, { status: EventStatus.COMPLETED }))}>{t("common.events.end")}</button>
        )}
        {manager && (
          <button className="link push-right" onClick={onEdit}>
            {t("common.actions.edit")}
          </button>
        )}
        {manager && (
          <button
            className="link danger"
            onClick={() => confirm(t("common.events.delete_confirm")) && act(api("DELETE", `/servers/${server.id}/events/${e.id}`))}
          >
            {t("common.actions.delete")}
          </button>
        )}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </li>
  );
}

function EventForm({ server, event, onClose }: { server: Server; event?: ScheduledEvent; onClose: () => void }) {
  const { t } = useT();
  const stages = server.channels.filter((c) => c.type === ChannelType.STAGE);
  const voices = server.channels.filter((c) => c.type === ChannelType.VOICE);
  const [kind, setKind] = useState<number>(event?.entity_type ?? (stages.length ? EventType.STAGE : EventType.VOICE));
  const [channel, setChannel] = useState(event?.channel_id ?? "");
  const [location, setLocation] = useState(event?.location ?? "");
  const [name, setName] = useState(event?.name ?? "");
  const [description, setDescription] = useState(event?.description ?? "");
  const [start, setStart] = useState(toLocalInput(event ? new Date(event.start_at) : new Date(Date.now() + 3600_000)));
  const [end, setEnd] = useState(event?.end_at ? toLocalInput(new Date(event.end_at)) : "");
  const [recurrence, setRecurrence] = useState(event?.recurrence ?? 0);
  const [error, setError] = useState("");
  const options = kind === EventType.STAGE ? stages : voices;
  const chosen = options.some((c) => c.id === channel) ? channel : (options[0]?.id ?? "");
  return (
    <Modal title={t(event ? "common.events.edit" : "common.events.create")} onClose={onClose}>
      <form
        className="stack"
        onSubmit={async (e) => {
          e.preventDefault();
          setError("");
          const body = {
            name,
            description,
            entity_type: kind,
            channel_id: kind === EventType.EXTERNAL ? undefined : chosen,
            location: kind === EventType.EXTERNAL ? location : undefined,
            start_at: new Date(start).toISOString(),
            end_at: end ? new Date(end).toISOString() : undefined,
            recurrence,
          };
          try {
            if (event) await api("PATCH", `/servers/${server.id}/events/${event.id}`, body);
            else await api("POST", `/servers/${server.id}/events`, body);
            onClose();
          } catch (err) {
            setError(errText(err));
          }
        }}
      >
        <fieldset className="row wrap">
          <legend>{t("common.events.where")}</legend>
          {[
            [EventType.STAGE, <Radio key="s" />, "common.events.type_stage"],
            [EventType.VOICE, <Volume2 key="v" />, "common.events.type_voice"],
            [EventType.EXTERNAL, <MapPin key="e" />, "common.events.type_external"],
          ].map(([k, icon, label]) => (
            <label key={k as number} className="check">
              <input type="radio" name="kind" checked={kind === k} onChange={() => setKind(k as number)} /> {icon} {t(label as string)}
            </label>
          ))}
        </fieldset>
        {kind === EventType.EXTERNAL ? (
          <label>
            {t("common.events.location")}
            <input value={location} onChange={(e) => setLocation(e.target.value)} maxLength={100} required placeholder={t("common.events.location_placeholder")} />
          </label>
        ) : (
          <label>
            {t("common.events.channel")}
            <select value={chosen} onChange={(e) => setChannel(e.target.value)} required>
              {options.length === 0 && <option value="">{t("common.events.no_channels")}</option>}
              {options.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <label>
          {t("common.events.name")}
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required />
        </label>
        <label>
          {t("common.events.description")}
          <textarea value={description} onChange={(e) => setDescription(e.target.value)} maxLength={1000} rows={3} />
        </label>
        <div className="row wrap">
          <label className="grow">
            {t("common.events.start_time")}
            <input type="datetime-local" value={start} onChange={(e) => setStart(e.target.value)} required />
          </label>
          <label className="grow">
            {t(kind === EventType.EXTERNAL ? "common.events.end_time_required" : "common.events.end_time")}
            <input type="datetime-local" value={end} onChange={(e) => setEnd(e.target.value)} required={kind === EventType.EXTERNAL} />
          </label>
        </div>
        <label>
          {t("common.events.repeat")}
          <select value={recurrence} onChange={(e) => setRecurrence(Number(e.target.value))}>
            {[0, 1, 2, 3, 4].map((r) => (
              <option key={r} value={r}>
                {t(`common.events.repeat_${r}`)}
              </option>
            ))}
          </select>
        </label>
        {error && <p className="error" role="alert">{error}</p>}
        <div className="row">
          <button type="button" onClick={onClose}>
            {t("common.actions.cancel")}
          </button>
          <button className="primary" type="submit">
            {t(event ? "common.actions.save" : "common.events.create")}
          </button>
        </div>
      </form>
    </Modal>
  );
}

/** A "starting soon" toast for events you're interested in. */
export function EventReminder() {
  const { state, dispatch, setView } = useApp();
  const { t } = useT();
  const e = state.reminder;
  useEffect(() => {
    if (!e) return;
    const timer = setTimeout(() => dispatch({ type: "dismiss_reminder" }), 60_000);
    return () => clearTimeout(timer);
  }, [e, dispatch]);
  if (!e) return null;
  return (
    <div className="toast" role="status">
      <span>
        <CalendarDays /> {t("common.events.reminder", { name: e.name, time: new Date(e.start_at).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }) })}
      </span>
      {e.channel_id && (
        <button
          className="link"
          onClick={() => {
            setView({ kind: "server", serverId: e.server_id, channelId: e.channel_id! });
            dispatch({ type: "dismiss_reminder" });
          }}
        >
          {t("common.events.go")}
        </button>
      )}
      <button className="icon-button" onClick={() => dispatch({ type: "dismiss_reminder" })} aria-label={t("common.actions.cancel")}>
        <X />
      </button>
    </div>
  );
}
