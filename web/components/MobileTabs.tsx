"use client";

import { useT } from "@/lib/i18n";
import { useUi } from "@/lib/ui";
import { useApp } from "./AppContext";
import { Avatar } from "./Avatar";
import { Compass, House, Users } from "lucide-react";

/** Phones: the bottom bar under the server and channel drawer. */
export function MobileTabs() {
  const { state, view, setView, status } = useApp();
  const { t } = useT();
  const ui = useUi();
  const incoming = Object.values(state.relationships).filter((r) => r.type === 3).length;
  const tabs = [
    { key: "servers", icon: <House />, label: t("common.nav.tab_home"), active: view.kind !== "discover" && !ui.settings, go: () => view.kind === "discover" && setView({ kind: "home" }) },
    { key: "friends", icon: <Users />, label: t("common.nav.tab_friends"), active: false, badge: incoming, go: () => { setView({ kind: "home" }); ui.setNavOpen(false); } },
    { key: "discover", icon: <Compass />, label: t("common.nav.tab_discover"), active: view.kind === "discover", go: () => setView({ kind: "discover" }) },
  ];
  return (
    <nav className="mobile-tabs" aria-label={t("common.nav.tabs")}>
      {tabs.map((x) => (
        <button key={x.key} className={x.active ? "active" : ""} aria-current={x.active ? "page" : undefined} onClick={x.go}>
          <span className="tab-icon" aria-hidden="true">
            {x.icon}
            {!!x.badge && <span className="tab-badge">{x.badge}</span>}
          </span>
          <span>{x.label}</span>
        </button>
      ))}
      <button className={ui.settings ? "active" : ""} onClick={() => ui.openSettings()}>
        <span className="tab-icon" aria-hidden="true">
          <Avatar user={state.me} size={24} status={status === "invisible" ? "offline" : status} />
        </span>
        <span>{t("common.nav.you")}</span>
      </button>
    </nav>
  );
}
