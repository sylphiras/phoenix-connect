"use client";

import { useT } from "@/lib/i18n";
import type { Attachment, Embed } from "@/lib/types";
import { FileText } from "lucide-react";

export function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function fit(w: number | null, h: number | null, maxW = 400, maxH = 300) {
  if (!w || !h) return { width: undefined, height: undefined };
  const scale = Math.min(1, maxW / w, maxH / h);
  return { width: Math.round(w * scale), height: Math.round(h * scale) };
}

export function Attachments({ items }: { items: Attachment[] }) {
  const { t } = useT();
  if (!items.length) return null;
  return (
    <div className="attachments">
      {items.map((a) => {
        if (a.content_type.startsWith("image/")) {
          const size = fit(a.width, a.height);
          return (
            <a key={a.id} href={a.url} target="_blank" rel="noopener noreferrer" className="attachment-media">
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img src={a.url} alt={a.description ?? a.filename} loading="lazy" width={size.width} height={size.height} />
            </a>
          );
        }
        if (a.content_type.startsWith("video/")) {
          return (
            <video key={a.id} className="attachment-media" src={a.url} controls preload="metadata" aria-label={a.description ?? a.filename} />
          );
        }
        if (a.content_type.startsWith("audio/")) {
          return (
            <div key={a.id} className="attachment-file">
              <span className="truncate">{a.filename}</span>
              <audio src={a.url} controls preload="none" aria-label={a.description ?? a.filename} />
            </div>
          );
        }
        return (
          <div key={a.id} className="attachment-file">
            <FileText aria-hidden="true" />
            <div className="attachment-file-name">
              <a href={`${a.url}&download=1`} download={a.filename} aria-label={t("common.chat.download", { name: a.filename })}>
                {a.filename}
              </a>
              <span className="muted">{formatSize(a.size)}</span>
            </div>
          </div>
        );
      })}
    </div>
  );
}

/**
 * A message that is nothing but a link to a GIF or picture shows only the picture, like Discord.
 * (With previews turned off in settings the link still shows, since CSS hides the preview.)
 */
export function isMediaOnly(content: string, embeds: Embed[] | undefined) {
  const text = content.trim();
  if (!text || /\s/.test(text) || embeds?.length !== 1) return false;
  const e = embeds[0];
  return (e.type === "gif" || e.type === "image") && !!e.image && e.url.replace(/\/$/, "") === text.replace(/\/$/, "");
}

export function Embeds({ items }: { items: Embed[] }) {
  if (!items?.length) return null;
  return (
    <div className="embeds">
      {items.map((e, i) =>
        e.type === "gif" && e.image ? (
          <a key={i} href={e.url} target="_blank" rel="noopener noreferrer nofollow" className="attachment-media gif-embed">
            {/* eslint-disable-next-line @next/next/no-img-element */}
            <img src={e.image} alt={e.title ?? "GIF"} loading="lazy" {...fit(e.width ?? null, e.height ?? null)} />
          </a>
        ) : e.type === "image" && e.image ? (
          <a key={i} href={e.url} target="_blank" rel="noopener noreferrer nofollow" className="attachment-media">
            {/* eslint-disable-next-line @next/next/no-img-element */}
            <img src={e.image} alt="" loading="lazy" style={{ maxWidth: 400, maxHeight: 300 }} />
          </a>
        ) : (
          <article key={i} className="embed" style={{ borderInlineStartColor: e.color ?? "var(--bg-3)" }}>
            {e.site_name && <div className="embed-site muted">{e.site_name}</div>}
            {e.title && (
              <a className="embed-title" href={e.url} target="_blank" rel="noopener noreferrer nofollow">
                {e.title}
              </a>
            )}
            {e.description && <p className="embed-description">{e.description}</p>}
            {e.image && (
              // eslint-disable-next-line @next/next/no-img-element
              <img className="embed-image" src={e.image} alt="" loading="lazy" />
            )}
          </article>
        ),
      )}
    </div>
  );
}
