"use client";

import { useT } from "@/lib/i18n";
import { useUi } from "@/lib/ui";

/** Menu button on phones: opens the server and channel drawer. Hidden on wide screens. */
export function NavButton() {
  const { setNavOpen } = useUi();
  const { t } = useT();
  return (
    <button className="icon-button nav-button" onClick={() => setNavOpen(true)} aria-label={t("common.nav.open_menu")} title={t("common.nav.open_menu")}>
      <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">
        <path fill="currentColor" d="M3 6h18v2H3zm0 5h18v2H3zm0 5h18v2H3z" />
      </svg>
    </button>
  );
}

/** Shows or hides the member list. */
export function MembersToggle() {
  const { showMembers, toggleMembers, sideOpen } = useUi();
  const { t } = useT();
  return (
    <button
      className={`icon-button members-toggle ${showMembers ? "on-desktop" : ""} ${sideOpen ? "on-phone" : ""}`}
      onClick={toggleMembers}
      aria-label={t("common.nav.member_list")}
      title={t("common.nav.member_list")}
      aria-pressed={showMembers}
    >
      <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">
        <path
          fill="currentColor"
          d="M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zm0 2c-3.3 0-7 1.6-7 4v2h14v-2c0-2.4-3.7-4-7-4zm7.5-2a3.5 3.5 0 1 0-.9-6.9 6 6 0 0 1 0 6.8c.3.1.6.1.9.1zm1.6 2.1c1.2.8 1.9 1.8 1.9 2.9v3h3v-2c0-1.9-2.4-3.3-4.9-3.9z"
        />
      </svg>
    </button>
  );
}
