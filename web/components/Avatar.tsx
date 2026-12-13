import type { User } from "@/lib/types";
import { displayName } from "@/lib/types";
import { Decoration } from "./Cosmetics";

const COLORS = ["#ff6a00", "#e0457b", "#7c5cff", "#2bb3a3", "#3b82f6", "#d97706"];

/**
 * `src` overrides the picture (a per-server avatar). `decorate` draws the user's avatar
 * decoration around it.
 */
export function Avatar({ user, size = 40, status, src, decorate }: { user: User | null | undefined; size?: number; status?: string; src?: string | null; decorate?: boolean }) {
  const name = displayName(user);
  const color = COLORS[Number(BigInt(user?.id ?? "0") % BigInt(COLORS.length))];
  const picture = src || user?.avatar_url;
  return (
    <span className="avatar" style={{ width: size, height: size }} aria-hidden="true">
      {picture ? (
        // eslint-disable-next-line @next/next/no-img-element
        <img src={picture} alt="" width={size} height={size} />
      ) : (
        <span className="avatar-fallback" style={{ background: color, fontSize: size * 0.42 }}>
          {name.slice(0, 1).toUpperCase()}
        </span>
      )}
      {decorate && user?.avatar_decoration && <Decoration id={user.avatar_decoration} size={size} />}
      {status && <span className={`presence presence-${status}`} />}
    </span>
  );
}

export function ServerIcon({ name, icon, size = 48 }: { name: string; icon: string | null; size?: number }) {
  if (icon) {
    // eslint-disable-next-line @next/next/no-img-element
    return <img className="server-icon-img" src={icon} alt="" width={size} height={size} />;
  }
  const initials = name
    .split(/\s+/)
    .map((w) => w[0])
    .join("")
    .slice(0, 3);
  return <span className="server-icon-text">{initials}</span>;
}
