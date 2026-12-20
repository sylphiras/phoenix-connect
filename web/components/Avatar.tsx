import type { User } from "@/lib/types";
import { displayName } from "@/lib/types";
import { Logo } from "./Logo";
import { AvatarDecoration } from "./Cosmetics";

const COLORS = ["#ff6a00", "#e0457b", "#7c5cff", "#2bb3a3", "#3b82f6", "#d97706"];

export function Avatar({ user, size = 40, status }: { user: User | null | undefined; size?: number; status?: string }) {
  const name = displayName(user);
  const color = COLORS[Number(BigInt(user?.id ?? "0") % BigInt(COLORS.length))];
  return (
    <span className="avatar" style={{ width: size, height: size }} aria-hidden="true">
      {user?.avatar_url ? (
        // eslint-disable-next-line @next/next/no-img-element
        <img src={user.avatar_url} alt="" width={size} height={size} />
      ) : user?.official ? (
        <span className="avatar-fallback avatar-official">
          <Logo size={Math.round(size * 0.62)} />
        </span>
      ) : (
        <span className="avatar-fallback" style={{ background: color, fontSize: size * 0.42 }}>
          {name.slice(0, 1).toUpperCase()}
        </span>
      )}
      {user?.cosmetics?.avatar_decoration && size >= 24 && <AvatarDecoration deco={user.cosmetics.avatar_decoration} />}
      {status && !user?.official && <span className={`presence presence-${status}`} />}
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
  return <span className="server-icon-text" aria-hidden="true">{initials}</span>;
}
