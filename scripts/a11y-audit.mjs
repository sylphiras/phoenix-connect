// Accessibility audit: runs axe-core (WCAG 2.2 A and AA rules) on every main screen of the web app.
// Usage: node scripts/a11y-audit.mjs [http://localhost:8000]   (the address that serves both the
// web app and /api, e.g. Caddy). Needs `playwright` and `axe-core` installed where Node can find
// them (CI: `npm i --no-save playwright axe-core` in scripts/). Creates throwaway users.
// Exits non-zero when any serious or critical problem is found.

import { createRequire } from "node:module";
import { readFileSync } from "node:fs";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_PATH ?? "playwright");
const axeSource = readFileSync(require.resolve(process.env.AXE_PATH ?? "axe-core/axe.min.js"), "utf8");

const BASE = process.argv[2] ?? "http://localhost:8000";
const API = `${BASE}/api/v1`;
const tag = Date.now().toString(36);
const failOn = new Set(["serious", "critical"]);

async function call(method, path, token, body) {
  const res = await fetch(API + path, {
    method,
    headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(`${method} ${path} -> ${res.status} ${JSON.stringify(json)}`);
  return json;
}

const a = await call("POST", "/auth/register", null, { username: `a11y_${tag}`, email: `a11y_${tag}@example.com`, password: "correct horse battery" });
const b = await call("POST", "/auth/register", null, { username: `pal_${tag}`, email: `pal_${tag}@example.com`, password: "correct horse battery" });
const server = await call("POST", "/servers", a.token, { name: `Audit ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const invite = await call("POST", `/channels/${general.id}/invites`, a.token, {});
await call("POST", `/invites/${invite.code}`, b.token);
await call("POST", `/channels/${general.id}/messages`, b.token, { content: "Hello **everyone**! Check https://example.com" });
await call("POST", `/channels/${general.id}/messages`, a.token, { content: "Welcome :)" });
await call("POST", "/users/@me/relationships", a.token, { username: b.user.username });
await call("PUT", `/users/@me/relationships/${a.user.id}`, b.token, { type: 1 });

const browser = await chromium.launch();
const results = [];

async function audit(page, name) {
  await page.waitForTimeout(400);
  await page.addScriptTag({ content: axeSource });
  const r = await page.evaluate(async () =>
    // eslint-disable-next-line no-undef
    axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } }),
  );
  results.push({ name, violations: r.violations });
  const bad = r.violations.filter((v) => failOn.has(v.impact));
  console.log(`${bad.length ? "✗" : "✓"} ${name}: ${r.violations.length} issue type(s), ${bad.length} serious or critical`);
}

async function loggedIn(viewport) {
  const ctx = await browser.newContext({ viewport, reducedMotion: "reduce" });
  await ctx.addInitScript((token) => localStorage.setItem("phoenix_token", token), a.token);
  const page = await ctx.newPage();
  return { ctx, page };
}

// Logged out
{
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await ctx.newPage();
  await page.goto(`${BASE}/login`);
  await page.waitForSelector("form");
  await audit(page, "Log in");
  await page.goto(`${BASE}/register`);
  await page.waitForSelector("form");
  await audit(page, "Register");
  await page.goto(`${BASE}/invite/${invite.code}`);
  await page.waitForLoadState("networkidle");
  await audit(page, "Invite page");
  await ctx.close();
}

// Logged in, desktop
{
  const { ctx, page } = await loggedIn({ width: 1366, height: 860 });
  await page.goto(`${BASE}/app`);
  await page.waitForSelector(".server-rail, nav", { timeout: 15000 });
  await page.waitForTimeout(1200);
  await audit(page, "Home and friends");

  await page.getByRole("button", { name: new RegExp(`Audit ${tag}`) }).first().click().catch(() => {});
  await page.waitForTimeout(1200);
  await audit(page, "Server channel with messages and members");

  const member = page.locator(".member-button").first();
  if (await member.count()) {
    await member.click();
    await page.waitForSelector(".profile-popout");
    await audit(page, "Profile card");
    await page.keyboard.press("Escape");
  }

  await page.keyboard.press("Control+k");
  await page.waitForTimeout(400);
  await audit(page, "Quick switcher");
  await page.keyboard.press("Escape");

  await page.keyboard.press("Control+/");
  await page.waitForTimeout(400);
  await audit(page, "Keyboard shortcuts");
  await page.keyboard.press("Escape");

  // Every settings page.
  await page.locator('[aria-label="User settings"], [title="User settings"]').first().click().catch(async () => {
    await page.locator(".user-panel button").last().click();
  });
  await page.waitForSelector(".settings-screen");
  const sections = await page.locator(".settings-nav ul button").allInnerTexts();
  for (const s of sections) {
    await page.locator(".settings-nav ul button", { hasText: s.trim() }).first().click();
    await page.waitForTimeout(500);
    await audit(page, `Settings: ${s.trim()}`);
  }
  await ctx.close();
}

// Logged in, phone
{
  const { ctx, page } = await loggedIn({ width: 390, height: 844 });
  await page.goto(`${BASE}/app`);
  await page.waitForTimeout(2000);
  await audit(page, "Phone: home");
  await ctx.close();
}

await browser.close();
if (process.env.A11Y_JSON) (await import("node:fs")).writeFileSync(process.env.A11Y_JSON, JSON.stringify(results, null, 1));

// Summary by rule
const byRule = new Map();
for (const { name, violations } of results) {
  for (const v of violations) {
    const e = byRule.get(v.id) ?? { impact: v.impact, help: v.help, screens: new Set(), targets: new Set() };
    e.screens.add(name);
    v.nodes.slice(0, 5).forEach((n) => e.targets.add(n.target.join(" ")));
    byRule.set(v.id, e);
  }
}
if (byRule.size) {
  console.log("\nIssues by rule:");
  for (const [id, e] of byRule) {
    console.log(`- [${e.impact}] ${id}: ${e.help}\n    screens: ${[...e.screens].join(", ")}\n    e.g. ${[...e.targets].slice(0, 4).join(" | ")}`);
  }
}
const serious = [...byRule.values()].filter((e) => failOn.has(e.impact)).length;
console.log(serious ? `\n${serious} serious or critical rule(s) failed` : "\nNo serious or critical accessibility problems found");
process.exit(serious ? 1 : 0);
