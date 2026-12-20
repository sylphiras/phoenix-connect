import { gatewayUrl } from "./api";

export type Dispatch = { t: string; d: any };
export type GatewayState = "connecting" | "ready" | "reconnecting" | "closed";

/** WebSocket client with heartbeats and automatic reconnects. */
export class GatewayClient {
  private ws: WebSocket | null = null;
  private heartbeat: ReturnType<typeof setInterval> | null = null;
  private retry = 0;
  private stopped = false;
  /** Rich presence this device shares, sent again after every reconnect. */
  private activities: unknown[] | null = null;

  constructor(
    private token: string,
    private onDispatch: (e: Dispatch) => void,
    private onState: (s: GatewayState) => void,
    private onAuthFailed: () => void,
  ) {}

  connect() {
    this.stopped = false;
    this.onState(this.retry === 0 ? "connecting" : "reconnecting");
    const ws = new WebSocket(gatewayUrl());
    this.ws = ws;
    ws.onmessage = (ev) => {
      const f = JSON.parse(ev.data);
      if (f.op === "hello") {
        ws.send(JSON.stringify({ op: "identify", d: { token: this.token } }));
        const interval = f.d.heartbeat_interval ?? 41250;
        this.heartbeat = setInterval(() => ws.send(JSON.stringify({ op: "heartbeat" })), interval);
      } else if (f.op === "dispatch") {
        if (f.t === "READY") {
          this.retry = 0;
          this.onState("ready");
          if (this.activities?.length) ws.send(JSON.stringify({ op: "presence_update", d: { activities: this.activities } }));
        }
        this.onDispatch({ t: f.t, d: f.d });
      }
    };
    ws.onclose = (ev) => {
      if (this.heartbeat) clearInterval(this.heartbeat);
      this.heartbeat = null;
      if (this.stopped) return this.onState("closed");
      if (ev.code === 4004) return this.onAuthFailed();
      this.onState("reconnecting");
      const delay = Math.min(30_000, 1000 * 2 ** this.retry) * (0.5 + Math.random() / 2);
      this.retry++;
      setTimeout(() => !this.stopped && this.connect(), delay);
    };
  }

  send(op: string, d: unknown) {
    if (op === "presence_update" && d && typeof d === "object" && "activities" in d) {
      this.activities = (d as { activities: unknown[] }).activities;
    }
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify({ op, d }));
  }

  setStatus(status: string) {
    this.ws?.readyState === WebSocket.OPEN && this.ws.send(JSON.stringify({ op: "presence_update", d: { status } }));
  }

  close() {
    this.stopped = true;
    this.ws?.close();
  }
}
