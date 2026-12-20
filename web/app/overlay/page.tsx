"use client";

// The in-game overlay. The desktop app shows this page in a transparent, always-on-top window over
// the game. Everything it shows comes from the main window through the app, so it needs no
// connection of its own.

import { useEffect, useState } from "react";
import { invokeNative, nativeInfo, onNative } from "@/lib/native";
import { useT } from "@/lib/i18n";
import type { OverlayState } from "@/components/Activity";
import { Headphones, HeadphoneOff, Mic, MicOff } from "lucide-react";

const EMPTY: OverlayState = { channel: null, members: [], muted: false, deafened: false, messages: [] };

function Face({ name, avatar, speaking }: { name: string; avatar: string | null; speaking?: boolean }) {
  return avatar ? (
    <img src={avatar} alt="" width={28} height={28} className={speaking ? "speaking" : ""} style={{ borderRadius: "50%" }} />
  ) : (
    <span aria-hidden="true" className={speaking ? "speaking" : ""} style={{ width: 28, height: 28, borderRadius: "50%", background: "#ff6a00", display: "grid", placeItems: "center", fontWeight: 700 }}>
      {name.slice(0, 1).toUpperCase()}
    </span>
  );
}

export default function OverlayPage() {
  const { t } = useT();
  const [state, setState] = useState<OverlayState>(EMPTY);
  const [interactive, setInteractive] = useState(false);
  const [hotkey, setHotkey] = useState("Shift+`");

  useEffect(() => {
    document.documentElement.classList.add("overlay");
    nativeInfo().then((i) => i && setHotkey(i.overlay_hotkey));
    invokeNative<OverlayState | null>("overlay_pull").then((s) => s && setState(s)).catch(() => {});
    return onNative((e) => {
      if (e.type === "overlay_state") setState(e.state);
      if (e.type === "overlay_visible") setInteractive(e.visible);
    });
  }, []);

  const act = (action: "mute" | "deafen") => invokeNative("overlay_action", { action }).catch(() => {});
  // Out of interactive mode, only show the voice panel while in a call and new messages briefly.
  const showVoice = interactive || state.channel !== null;

  return (
    <div className={`overlay-root ${interactive ? "interactive" : ""}`}>
      {showVoice && (
        <section className="overlay-panel overlay-voice" aria-label={t("common.overlay.talking")}>
          <h2>{state.channel ? `🔊 ${state.channel}` : t("common.overlay.talking")}</h2>
          {state.channel === null && <p>{t("common.overlay.not_in_voice")}</p>}
          <ul>
            {state.members.map((m) => (
              <li key={m.id}>
                <Face name={m.name} avatar={m.avatar} speaking={m.speaking} />
                <span className="truncate">{m.name}</span>
                {m.muted && <MicOff aria-label={t("common.overlay.mute")} width={14} height={14} />}
              </li>
            ))}
          </ul>
          {state.channel && (
            <div className="overlay-controls">
              <button className="icon-button" onClick={() => act("mute")} aria-pressed={state.muted} aria-label={state.muted ? t("common.overlay.unmute") : t("common.overlay.mute")}>
                {state.muted ? <MicOff /> : <Mic />}
              </button>
              <button className="icon-button" onClick={() => act("deafen")} aria-pressed={state.deafened} aria-label={state.deafened ? t("common.overlay.undeafen") : t("common.overlay.deafen")}>
                {state.deafened ? <HeadphoneOff /> : <Headphones />}
              </button>
            </div>
          )}
        </section>
      )}
      {(interactive || state.messages.length > 0) && (
        <section className="overlay-panel overlay-messages" aria-label={t("common.overlay.messages")} aria-live="polite">
          <h2>{t("common.overlay.messages")}</h2>
          {state.messages.length === 0 && <p>{t("common.overlay.no_messages")}</p>}
          <ul>
            {state.messages.map((m) => (
              <li key={m.id} className="msg">
                <strong>
                  {m.author} <small>{m.where}</small>
                </strong>
                <span>{m.text}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      <div className="overlay-hint">{t("common.overlay.hide", { hotkey })}</div>
    </div>
  );
}
