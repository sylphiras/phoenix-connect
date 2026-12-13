import { Fragment, type ReactNode } from "react";
import { ChannelMention, RoleMention, UserMention } from "./Mention";
import { emojiUrl } from "@/lib/customEmoji";

export function CustomEmojiImg({ name, id, size }: { name: string; id: string; size?: number }) {
  // eslint-disable-next-line @next/next/no-img-element
  return <img className="custom-emoji" src={emojiUrl(id)} alt={`:${name}:`} title={`:${name}:`} draggable={false} loading="lazy" style={size ? { width: size, height: size } : undefined} />;
}

// A small, safe Markdown subset for chat. It builds React elements (never raw HTML),
// so message content can't inject markup or scripts.
//   **bold**  *italic*  __underline__  ~~strike~~  ||spoiler||  `code`  ```blocks```  > quotes  links

const INLINE: [RegExp, (m: RegExpExecArray, key: number) => ReactNode][] = [
  [/`([^`\n]+)`/, (m, k) => <code key={k}>{m[1]}</code>],
  [/<@!?(\d+)>/, (m, k) => <UserMention key={k} id={m[1]} />],
  [/<@&(\d+)>/, (m, k) => <RoleMention key={k} id={m[1]} />],
  [/<#(\d+)>/, (m, k) => <ChannelMention key={k} id={m[1]} />],
  [/<a?:(\w{2,32}):(\d+)>/, (m, k) => <CustomEmojiImg key={k} name={m[1]} id={m[2]} />],
  [/@(everyone|here)\b/, (m, k) => <span key={k} className="mention">{m[0]}</span>],
  [/\*\*([\s\S]+?)\*\*/, (m, k) => <strong key={k}>{inline(m[1])}</strong>],
  [/__([\s\S]+?)__/, (m, k) => <u key={k}>{inline(m[1])}</u>],
  [/\*([^*\n]+)\*/, (m, k) => <em key={k}>{inline(m[1])}</em>],
  [/~~([\s\S]+?)~~/, (m, k) => <s key={k}>{inline(m[1])}</s>],
  [/\|\|([\s\S]+?)\|\|/, (m, k) => <Spoiler key={k}>{inline(m[1])}</Spoiler>],
  [
    /\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/,
    (m, k) => (
      <a key={k} href={m[2]} target="_blank" rel="noopener noreferrer nofollow" title={m[2]}>
        {m[1]}
      </a>
    ),
  ],
  [
    /https?:\/\/[^\s<]+[^\s<.,:;"')\]!?]/,
    (m, k) => (
      <a key={k} href={m[0]} target="_blank" rel="noopener noreferrer nofollow">
        {m[0]}
      </a>
    ),
  ],
];

function Spoiler({ children }: { children: ReactNode }) {
  return (
    <span
      className="spoiler"
      role="button"
      tabIndex={0}
      aria-label="Spoiler, press to reveal"
      onClick={(e) => e.currentTarget.classList.add("revealed")}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && e.currentTarget.classList.add("revealed")}
    >
      {children}
    </span>
  );
}

function inline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  let rest = text;
  let key = 0;
  while (rest) {
    let best: { idx: number; m: RegExpExecArray; render: (m: RegExpExecArray, k: number) => ReactNode } | null = null;
    for (const [re, render] of INLINE) {
      const m = re.exec(rest);
      if (m && (best === null || m.index < best.idx)) best = { idx: m.index, m, render };
    }
    if (!best) {
      out.push(rest);
      break;
    }
    if (best.idx > 0) out.push(rest.slice(0, best.idx));
    out.push(best.render(best.m, key++));
    rest = rest.slice(best.idx + best.m[0].length);
  }
  return out;
}

const ONLY_EMOJI = /^(?:\s*(?:<a?:\w{2,32}:\d+>|\p{Extended_Pictographic}(?:\uFE0F|\u200D\p{Extended_Pictographic}|\p{Emoji_Modifier})*)\s*){1,27}$/u;

export function Markdown({ text, jumbo = false }: { text: string; jumbo?: boolean }) {
  if (jumbo && ONLY_EMOJI.test(text)) return <span className="jumbo">{inline(text.trim())}</span>;
  const blocks: ReactNode[] = [];
  const parts = text.split(/```(?:([\w+-]+)\n)?([\s\S]*?)```/g);
  // split() with 2 capture groups yields [text, lang, code, text, lang, code, ...]
  for (let i = 0; i < parts.length; i += 3) {
    const plain = parts[i];
    if (plain) {
      const lines = plain.split("\n");
      lines.forEach((line, j) => {
        const quote = /^> ?(.*)$/.exec(line);
        const heading = /^(#{1,3}) (.+)$/.exec(line);
        if (quote) blocks.push(<blockquote key={`${i}-${j}`}>{inline(quote[1])}</blockquote>);
        else if (heading) {
          const Tag = (`h${heading[1].length + 2}` as "h3" | "h4" | "h5");
          blocks.push(<Tag key={`${i}-${j}`}>{inline(heading[2])}</Tag>);
        } else
          blocks.push(
            <Fragment key={`${i}-${j}`}>
              {inline(line)}
              {j < lines.length - 1 && <br />}
            </Fragment>,
          );
      });
    }
    if (i + 2 < parts.length) {
      blocks.push(
        <pre key={`code-${i}`} data-lang={parts[i + 1] || undefined}>
          <code>{parts[i + 2].replace(/\n$/, "")}</code>
        </pre>,
      );
    }
  }
  return <>{blocks}</>;
}
