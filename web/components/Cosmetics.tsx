"use client";

/* Profile cosmetics, all original designs: avatar decorations (SVG frames drawn around the
   avatar), profile effects (animated layers over the profile card), and nameplates (a gradient
   behind your name in the member list). */

import { useId, type CSSProperties, type ReactNode } from "react";
import { Heart } from "lucide-react";

/* ---------- Avatar decorations ---------- */

/** Drawn in a 120x120 box; the avatar is the circle of radius 50 in the middle. */
export function Decoration({ id, size }: { id: string; size: number }) {
  const uid = useId().replace(/:/g, "");
  const g = (n: string) => `${uid}-${n}`;
  const box = size * 1.2;
  let body: ReactNode = null;
  switch (id) {
    case "ember_ring":
      body = (
        <>
          <defs>
            <linearGradient id={g("a")} x1="0" y1="0" x2="1" y2="1">
              <stop offset="0" stopColor="#ffd166" />
              <stop offset=".5" stopColor="#ff6a00" />
              <stop offset="1" stopColor="#d62828" />
            </linearGradient>
          </defs>
          <g className="deco-spin">
            <circle cx="60" cy="60" r="54" fill="none" stroke={`url(#${g("a")})`} strokeWidth="6" strokeDasharray="30 8 14 8" strokeLinecap="round" />
          </g>
          {[20, 95, 170, 250, 320].map((a, i) => (
            <circle key={a} className="deco-ember" style={{ animationDelay: `${i * 0.5}s` } as CSSProperties} cx={60 + 56 * Math.cos((a * Math.PI) / 180)} cy={60 + 56 * Math.sin((a * Math.PI) / 180)} r="2.4" fill="#ffb347" />
          ))}
        </>
      );
      break;
    case "flame_crown":
      body = (
        <>
          <defs>
            <linearGradient id={g("f")} x1="0" y1="1" x2="0" y2="0">
              <stop offset="0" stopColor="#ff3d00" />
              <stop offset=".6" stopColor="#ff9100" />
              <stop offset="1" stopColor="#ffe082" />
            </linearGradient>
          </defs>
          <circle cx="60" cy="60" r="53" fill="none" stroke="#ff6a00" strokeWidth="3" />
          <g className="deco-flicker">
            <path d="M40 14 C36 4 44 -2 44 -2 C44 6 52 6 50 14 Z" fill={`url(#${g("f")})`} />
            <path d="M54 10 C50 -4 60 -10 60 -10 C60 0 70 0 66 10 Z" fill={`url(#${g("f")})`} />
            <path d="M70 14 C68 6 76 6 76 -2 C76 -2 84 4 80 14 Z" fill={`url(#${g("f")})`} />
          </g>
        </>
      );
      break;
    case "phoenix_wings":
      body = (
        <>
          <defs>
            <linearGradient id={g("w")} x1="0" y1="0" x2="1" y2="0">
              <stop offset="0" stopColor="#ffd166" />
              <stop offset="1" stopColor="#ff4d00" />
            </linearGradient>
          </defs>
          <circle cx="60" cy="60" r="53" fill="none" stroke="#ff8a00" strokeWidth="3" />
          <g className="deco-flap-l">
            <path d="M12 70 C-4 52 0 30 6 22 C10 36 14 40 18 42 C10 30 14 20 18 14 C22 30 26 36 30 38 Z" fill={`url(#${g("w")})`} opacity=".95" />
          </g>
          <g className="deco-flap-r">
            <path d="M108 70 C124 52 120 30 114 22 C110 36 106 40 102 42 C110 30 106 20 102 14 C98 30 94 36 90 38 Z" fill={`url(#${g("w")})`} opacity=".95" />
          </g>
        </>
      );
      break;
    case "halo":
      body = (
        <>
          <ellipse className="deco-bob" cx="60" cy="8" rx="30" ry="7" fill="none" stroke="#ffe08a" strokeWidth="4" style={{ filter: "drop-shadow(0 0 4px #ffd54f)" }} />
          <circle cx="60" cy="60" r="53" fill="none" stroke="#fff3c4" strokeWidth="2" opacity=".7" />
        </>
      );
      break;
    case "starfield":
      body = (
        <>
          <circle cx="60" cy="60" r="54" fill="none" stroke="#1e2a78" strokeWidth="7" />
          {Array.from({ length: 12 }, (_, i) => {
            const a = (i * 30 + 10) * (Math.PI / 180);
            return <circle key={i} className="deco-twinkle" style={{ animationDelay: `${(i % 4) * 0.4}s` } as CSSProperties} cx={60 + 54 * Math.cos(a)} cy={60 + 54 * Math.sin(a)} r={i % 3 === 0 ? 2.2 : 1.3} fill="#fff" />;
          })}
        </>
      );
      break;
    case "frost":
      body = (
        <>
          <defs>
            <linearGradient id={g("i")} x1="0" y1="0" x2="1" y2="1">
              <stop offset="0" stopColor="#e0f7ff" />
              <stop offset="1" stopColor="#4fc3f7" />
            </linearGradient>
          </defs>
          <circle cx="60" cy="60" r="54" fill="none" stroke={`url(#${g("i")})`} strokeWidth="5" />
          {[[16, 18], [104, 20], [12, 98], [106, 100]].map(([x, y], i) => (
            <g key={i} className="deco-twinkle" style={{ animationDelay: `${i * 0.5}s` } as CSSProperties} stroke="#e0f7ff" strokeWidth="2" strokeLinecap="round">
              <line x1={x - 7} y1={y} x2={x + 7} y2={y} />
              <line x1={x} y1={y - 7} x2={x} y2={y + 7} />
              <line x1={x - 5} y1={y - 5} x2={x + 5} y2={y + 5} />
              <line x1={x - 5} y1={y + 5} x2={x + 5} y2={y - 5} />
            </g>
          ))}
        </>
      );
      break;
    case "leafy":
      body = (
        <>
          <circle cx="60" cy="60" r="54" fill="none" stroke="#5a8f29" strokeWidth="3" />
          {Array.from({ length: 9 }, (_, i) => {
            const deg = i * 40 - 90;
            const a = (deg * Math.PI) / 180;
            return <ellipse key={i} cx={60 + 54 * Math.cos(a)} cy={60 + 54 * Math.sin(a)} rx="8" ry="3.6" fill={i % 2 ? "#7cb342" : "#9ccc65"} transform={`rotate(${deg + 45} ${60 + 54 * Math.cos(a)} ${60 + 54 * Math.sin(a)})`} />;
          })}
        </>
      );
      break;
    case "neon":
      body = <circle className="deco-pulse" cx="60" cy="60" r="54" fill="none" stroke="#ff2bd6" strokeWidth="4" style={{ filter: "drop-shadow(0 0 5px #ff2bd6) drop-shadow(0 0 2px #7df9ff)" }} />;
      break;
    case "rainbow": {
      const colors = ["#ff595e", "#ff924c", "#ffca3a", "#8ac926", "#1982c4", "#6a4c93"];
      const c = 2 * Math.PI * 54;
      body = (
        <g className="deco-spin">
          {colors.map((col, i) => (
            <circle key={col} cx="60" cy="60" r="54" fill="none" stroke={col} strokeWidth="6" strokeDasharray={`${c / 6} ${c}`} strokeDashoffset={(-c / 6) * i} />
          ))}
        </g>
      );
      break;
    }
    case "crescent":
      body = (
        <>
          <circle cx="60" cy="60" r="53" fill="none" stroke="#b39ddb" strokeWidth="2.5" />
          <g className="deco-bob">
            <path d="M104 4 A18 18 0 1 0 116 32 A14 14 0 1 1 104 4 Z" fill="#fff6c9" style={{ filter: "drop-shadow(0 0 3px #fff1a8)" }} />
          </g>
          <circle className="deco-twinkle" cx="92" cy="28" r="1.6" fill="#fff" />
        </>
      );
      break;
    default:
      return null;
  }
  return (
    <svg className="avatar-deco" width={box} height={box} viewBox="0 0 120 120" style={{ left: -(box - size) / 2, top: -(box - size) / 2 }} aria-hidden="true" overflow="visible">
      {body}
    </svg>
  );
}

/* ---------- Profile effects ---------- */

/** Spread n particles out evenly with a little jitter that's the same every render. */
function particles(n: number, render: (i: number, style: CSSProperties) => ReactNode) {
  return Array.from({ length: n }, (_, i) => {
    const r = ((i * 7919) % 97) / 97;
    const style = {
      left: `${((i + 0.5) / n) * 100 + (r - 0.5) * 8}%`,
      animationDelay: `${(r * 4).toFixed(2)}s`,
      animationDuration: `${(3 + r * 3).toFixed(2)}s`,
      "--drift": `${(r - 0.5) * 40}px`,
      "--size": `${0.6 + r * 0.8}`,
    } as CSSProperties;
    return render(i, style);
  });
}

const CONFETTI = ["#ff595e", "#ffca3a", "#8ac926", "#1982c4", "#ff924c", "#c77dff"];

export function ProfileEffect({ id }: { id: string | null | undefined }) {
  if (!id) return null;
  let body: ReactNode = null;
  switch (id) {
    case "embers":
      body = particles(16, (i, s) => <span key={i} className="fx-p fx-rise fx-ember" style={s} />);
      break;
    case "snowfall":
      body = particles(22, (i, s) => <span key={i} className="fx-p fx-fall fx-snow" style={s} />);
      break;
    case "sparkles":
      body = particles(12, (i, s) => <span key={i} className="fx-p fx-twinkle fx-sparkle" style={{ ...s, top: `${(i * 37) % 90}%` }} />);
      break;
    case "aurora":
      body = <span className="fx-aurora" />;
      break;
    case "hearts":
      body = particles(10, (i, s) => (
        <span key={i} className="fx-p fx-rise fx-heart" style={s}>
          <Heart fill="currentColor" strokeWidth={0} />
        </span>
      ));
      break;
    case "confetti":
      body = particles(24, (i, s) => <span key={i} className="fx-p fx-fall fx-confetti" style={{ ...s, background: CONFETTI[i % CONFETTI.length] }} />);
      break;
    case "rain":
      body = particles(28, (i, s) => <span key={i} className="fx-p fx-fall fx-rain" style={{ ...s, animationDuration: `${0.7 + (i % 5) * 0.1}s` }} />);
      break;
    case "fireflies":
      body = particles(10, (i, s) => <span key={i} className="fx-p fx-wander fx-firefly" style={{ ...s, top: `${20 + ((i * 53) % 70)}%` }} />);
      break;
    default:
      return null;
  }
  return (
    <div className={`profile-effect fx-${id}`} aria-hidden="true">
      {body}
    </div>
  );
}

/* ---------- Nameplates ---------- */

export function nameplateClass(id: string | null | undefined) {
  return id ? `nameplate np-${id}` : "";
}
