"use client";

import { createContext, useContext, useEffect, useReducer, useRef, useState, type Dispatch, type ReactNode } from "react";
import { useRouter } from "next/navigation";
import { api, getToken, setToken } from "@/lib/api";
import { GatewayClient, type GatewayState } from "@/lib/gateway";
import { initialState, reducer, type Action, type State } from "@/lib/store";

export type View =
  | { kind: "home"; dmId?: string; messageId?: string }
  | { kind: "discover" }
  | { kind: "nest"; nestId: string; tab?: "chat" | "board" | "notes" | "media"; messageId?: string }
  | { kind: "server"; serverId: string; channelId?: string; threadId?: string; messageId?: string };

interface AppCtx {
  state: State;
  dispatch: Dispatch<Action>;
  connection: GatewayState;
  view: View;
  setView: (v: View) => void;
  setStatus: (s: string) => void;
  send: (op: string, d: unknown) => void;
  status: string;
  logout: () => Promise<void>;
}

const Ctx = createContext<AppCtx | null>(null);
const VIEW_KEY = "phoenix_view";

export function AppProvider({ children }: { children: ReactNode }) {
  const router = useRouter();
  const [state, dispatch] = useReducer(reducer, initialState);
  const [connection, setConnection] = useState<GatewayState>("connecting");
  const [view, setViewState] = useState<View>({ kind: "home" });
  const [status, setStatusState] = useState("online");
  const gw = useRef<GatewayClient | null>(null);

  useEffect(() => {
    const token = getToken();
    if (!token) {
      router.replace("/login");
      return;
    }
    try {
      const saved = localStorage.getItem(VIEW_KEY);
      if (saved) setViewState(JSON.parse(saved));
    } catch {}
    const client = new GatewayClient(
      token,
      (e) => {
        dispatch({ type: "dispatch", t: e.t, d: e.d });
        // Side effects like desktop notifications listen here, outside the reducer.
        window.dispatchEvent(new CustomEvent("phoenix:event", { detail: e }));
      },
      setConnection,
      () => {
        setToken(null);
        router.replace("/login");
      },
    );
    gw.current = client;
    client.connect();
    const timer = setInterval(() => dispatch({ type: "typing_expire" }), 2000);
    return () => {
      clearInterval(timer);
      client.close();
    };
  }, [router]);

  // If the saved server or channel went away, fall back to something that exists.
  useEffect(() => {
    if (connection === "ready" && view.kind === "nest" && !state.nests[view.nestId]) {
      setViewState({ kind: "home" });
      return;
    }
    if (connection !== "ready" || view.kind !== "server") return;
    const s = state.servers[view.serverId];
    if (!s) setViewState({ kind: "home" });
    else if (view.channelId && !s.channels.some((c) => c.id === view.channelId)) {
      setViewState({ kind: "server", serverId: s.id });
    }
  }, [connection, state.servers, state.nests, view]);

  const setView = (v: View) => {
    setViewState(v);
    // A message to jump to is a one-off, so don't bring it back after a reload.
    const { messageId: _drop, ...keep } = v as View & { messageId?: string };
    void _drop;
    localStorage.setItem(VIEW_KEY, JSON.stringify(keep));
  };

  const setStatus = (s: string) => {
    setStatusState(s);
    gw.current?.setStatus(s);
  };

  const logout = async () => {
    try {
      await api("POST", "/auth/logout");
    } catch {}
    gw.current?.close();
    setToken(null);
    localStorage.removeItem(VIEW_KEY);
    router.replace("/login");
  };

  return (
    <Ctx.Provider
      value={{ state, dispatch, connection, view, setView, setStatus, status, logout, send: (op, d) => gw.current?.send(op, d) }}
    >
      {children}
    </Ctx.Provider>
  );
}

export function useApp() {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useApp outside AppProvider");
  return ctx;
}
