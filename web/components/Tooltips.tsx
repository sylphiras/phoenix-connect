"use client";

import { useEffect, useState } from "react";

/** Where Discord-style dark tooltips replace the browser's plain ones, and which side they open on. */
const AREAS: [string, "right" | "top"][] = [
  [".server-rail", "right"],
  [".message-actions", "top"],
  [".chat-header", "top"],
  [".voice-controls", "top"],
  [".user-bar", "top"],
  [".composer-row", "top"],
  [".voice-bar", "top"],
  [".reactions", "top"],
];

/** One shared tooltip: hover or focus anything with a title in those areas. Renders a single bubble. */
export function Tooltips() {
  const [tip, setTip] = useState<{ text: string; x: number; y: number; side: "right" | "top" } | null>(null);
  useEffect(() => {
    let current: HTMLElement | null = null;
    const show = (e: Event) => {
      const target = e.target as HTMLElement | null;
      const el = target?.closest?.<HTMLElement>("[title], [data-tip]");
      if (!el || el === current) return;
      const area = AREAS.find(([sel]) => el.closest(sel));
      if (!area) return;
      // Keep the text, and drop the title so the browser's own tooltip doesn't show too.
      if (el.title) {
        el.dataset.tip = el.title;
        el.removeAttribute("title");
      }
      const text = el.dataset.tip;
      if (!text) return;
      current = el;
      const r = el.getBoundingClientRect();
      setTip(area[1] === "right" ? { text, x: r.right + 12, y: r.top + r.height / 2, side: "right" } : { text, x: r.left + r.width / 2, y: r.top - 8, side: "top" });
    };
    const hide = (e: Event) => {
      if (!current) return;
      const to = (e as MouseEvent).relatedTarget as Node | null;
      if (to && current.contains(to)) return;
      current = null;
      setTip(null);
    };
    const clear = () => {
      current = null;
      setTip(null);
    };
    document.addEventListener("mouseover", show);
    document.addEventListener("focusin", show);
    document.addEventListener("mouseout", hide);
    document.addEventListener("focusout", hide);
    document.addEventListener("mousedown", clear);
    window.addEventListener("scroll", clear, true);
    return () => {
      document.removeEventListener("mouseover", show);
      document.removeEventListener("focusin", show);
      document.removeEventListener("mouseout", hide);
      document.removeEventListener("focusout", hide);
      document.removeEventListener("mousedown", clear);
      window.removeEventListener("scroll", clear, true);
    };
  }, []);
  if (!tip) return null;
  return (
    <div className={`tooltip tooltip-${tip.side}`} role="tooltip" style={{ left: tip.x, top: tip.y }}>
      {tip.text}
    </div>
  );
}
