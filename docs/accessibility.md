# Accessibility audit

Phoenix Connect aims for **WCAG 2.2 level AA** in the web app and the desktop and mobile apps
(which show the same web app).

## Automated audit (every pull request)

`scripts/a11y-audit.mjs` signs in as a test user and runs [axe-core](https://github.com/dequelabs/axe-core)
with the WCAG 2.0, 2.1 and 2.2 A and AA rules plus axe's best practices on:

- Log in, Register and an invite page
- Home and friends, a server channel with messages and the member list, a profile card
- The quick switcher (Ctrl+K) and the keyboard shortcuts list (Ctrl+/)
- Every page of User settings
- The home screen at phone size

CI (`.github/workflows/ci.yml`, job *accessibility*) fails on any **serious** or **critical**
problem. To run it yourself against a running server:

```sh
cd scripts && npm i --no-save playwright axe-core && npx playwright install chromium && cd ..
node scripts/a11y-audit.mjs http://localhost:8000
```

## Audit of December 2026 (Phase 7)

The first full run found 10 kinds of problems across 21 screens. All serious and critical ones are
fixed:

| Problem | Impact | Where | Fix |
|---|---|---|---|
| Text too faint to read | Serious | Offline members, the green *Add friend* tab | Offline members are dimmed less (contrast now above 4.5:1); darker text on green |
| Visible text not part of the button's name | Serious | Server icons in the rail, your user button, *Close settings* | The full name is the button's text for screen readers; the initials and "ESC" are marked as decoration |
| Invalid ARIA on the message box | Critical | Message box | Removed `aria-expanded` from the text box; `aria-controls` only while suggestions show |
| List items outside a list | Serious | Messages, friends list | The message list is a real list that announces new messages politely; the friends list keeps its list role |
| Buttons inside list options | Serious | Quick switcher | Each result is one option button |
| Scroll area unreachable by keyboard | Serious | Keyboard shortcuts | The list is a focusable, labelled region |
| Invalid description list | Serious | My account | The *Edit* buttons sit in their own `<dd>` |
| Headings skip a level | Moderate | Voice & video, Keybinds | Section headings are `<h2>` under the page's `<h1>` |
| ARIA role not suited to the element | Minor | Lists | Fixed with the list changes above |
| Content outside landmarks | Moderate | Hover tooltips | Left as is: tooltips repeat a control's own name, so nothing is lost |

## What still needs people

Automated tools catch about a third to a half of accessibility problems. Before each major release:

- **Screen readers**: walk through signing up, joining a server, chatting, joining voice and
  changing settings with NVDA (Windows), VoiceOver (macOS and iOS) and TalkBack (Android).
- **Keyboard only**: everything above with no mouse; focus must always be visible.
- **Zoom and text size**: 200% browser zoom and the largest font size in *Settings > Accessibility*.
- **Reduced motion**: with the system setting on, nothing should animate.
- **Desktop app**: the overlay and tray menu with a screen reader.
