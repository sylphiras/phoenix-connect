// End-to-end check of Phase 8 (Plus, donations, Flares, the Shop, gifts, the marketplace, payouts)
// against a server running with the test payment provider:
//   PHOENIX_PAYMENTS=test phoenix-server serve
// Usage: node scripts/billing-test.mjs [http://localhost:8080]
// Run it on a fresh database for the staff checks (the first account becomes the Owner).
const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
let fails = 0;
const check = (c, w) => { console.log(`${c ? "✓" : "✗"} ${w}`); if (!c) fails++; };
async function call(method, path, token, body) {
  const res = await fetch(API + path, { method, headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
  const json = await res.json().catch(() => null);
  return { status: res.status, json };
}
const tag = Date.now().toString(36);
const reg = async (n) => (await call("POST", "/auth/register", null, { username: `${n}_${tag}`, email: `${n}_${tag}@example.com`, password: "correct horse battery" })).json;
const has = (u, badge) => u.badges.some((b) => b.id === badge);

const inst = await call("GET", "/instance");
if (!inst.json.payments?.test_mode) {
  console.log("Skipped: start the server with PHOENIX_PAYMENTS=test to run the billing checks.");
  process.exit(0);
}
const owner = await reg("owner");
const isOwner = owner.user.staff_rank === "owner";
const alice = await reg("alice");
const bob = await reg("bob");
const A = alice.token, B = bob.token, O = owner.token;

// ---------- Plus ----------
let r = await call("GET", "/billing", A);
check(r.json.enabled && r.json.test_mode && r.json.prices.plus_monthly_cents === 299, "billing overview shows prices");
r = await call("POST", "/billing/plus", A, { interval: "month" });
check(r.json.completed === true, "subscribe to Plus (test checkout completes)");
r = await call("GET", "/users/@me", A);
check(r.json.plus === true && has(r.json, "plus"), "Plus is active with the Plus badge");
r = await call("POST", "/billing/plus", A, { interval: "year" });
check(r.status === 409, "can't subscribe twice");
r = await call("GET", "/billing", A);
const plusSub = r.json.subscriptions.find((s) => s.kind === "plus");
check(plusSub && r.json.payments.length === 1, "subscription and payment are listed");

// ---------- Donations ----------
r = await call("POST", "/billing/donate", B, { amount_cents: 50 });
check(r.status === 400, "donation below the minimum is refused");
r = await call("POST", "/billing/donate", B, { amount_cents: 500 });
check(r.json.completed, "donate $5");
const donation = r.json.payment_id;
r = await call("GET", "/users/@me", B);
check(has(r.json, "supporter") && !r.json.plus, "donor gets the Phoenix Supporter badge");

// ---------- Plus limits ----------
const server = (await call("POST", "/servers", A, { name: `Shop ${tag}` })).json;
const general = server.channels.find((c) => c.name === "general");
r = await call("POST", `/channels/${general.id}/messages`, A, { content: "x".repeat(3000) });
check(r.status === 200, "Plus member can send a 3,000 character message");
const invite = (await call("POST", `/channels/${general.id}/invites`, A, {})).json;
await call("POST", `/invites/${invite.code}`, B);
r = await call("POST", `/channels/${general.id}/messages`, B, { content: "x".repeat(3000) });
check(r.status === 400, "without Plus, 2,000 characters is the limit");

// ---------- Flares ----------
r = await call("GET", "/users/@me/flares", A);
check(r.json.flares.length === 1 && r.json.flares[0].source === "plus", "Plus comes with one Flare");
check(r.json.price_cents === 159, "Plus members get 20% off Flares");
r = await call("POST", "/users/@me/flares", A, { quantity: 2 });
check(r.json.completed, "buy 2 Flares");
let flares = (await call("GET", "/users/@me/flares", A)).json.flares;
check(flares.length === 3, "now has 3 Flares");
r = await call("GET", `/servers/${server.id}/flares`, A);
check(r.json.level === 0 && r.json.perks.stickers === 5, "new server is Level 0 with 5 sticker slots");
for (const f of flares.slice(0, 2)) await call("PUT", `/users/@me/flares/${f.id}`, A, { server_id: server.id });
r = await call("GET", `/servers/${server.id}/flares`, A);
check(r.json.count === 2 && r.json.level === 1 && r.json.perks.stickers === 15, "2 Flares reach Level 1");
check(r.json.givers.length === 1 && r.json.givers[0].count === 2, "server lists who gives Flares");
r = await call("PUT", `/users/@me/flares/${flares[0].id}`, A, { server_id: null });
check(r.status === 400, "a Flare can't be moved in its first 7 days");
r = await call("GET", "/users/@me", A);
check(r.json.badges.some((b) => b.id === "flare"), "giving Flares adds the Flare badge");
r = await call("PATCH", `/servers/${server.id}`, A, { vanity_code: `shop-${tag}` });
check(r.status === 403, "custom invite link needs Level 3");
r = await call("PUT", `/users/@me/flares/${flares[2].id}`, B, { server_id: server.id });
check(r.status === 404, "can't use someone else's Flare");

// ---------- Shop ----------
r = await call("GET", "/shop", A);
const items = r.json.items;
const free = items.find((i) => i.price_cents === 0 && i.kind === "avatar_decoration");
const wings = items.find((i) => i.sku === "deco-phoenix-wings");
const nova = items.find((i) => i.sku === "deco-supernova");
check(free?.owned && wings && !wings.owned, "Shop lists free (owned) and paid items");
r = await call("PUT", "/users/@me/cosmetics", A, { kind: "avatar_decoration", item_id: wings.id });
check(r.status === 403, "can't wear an item you haven't bought");
r = await call("PUT", "/users/@me/cosmetics", A, { kind: "avatar_decoration", item_id: free.id });
r = await call("GET", "/users/@me", A);
check(r.json.cosmetics?.avatar_decoration?.style === free.style, "wear a free decoration");
r = await call("POST", `/shop/items/${wings.id}/purchase`, A, {});
check(r.json.completed, "buy Phoenix Wings");
await call("PUT", "/users/@me/cosmetics", A, { kind: "avatar_decoration", item_id: wings.id });
r = await call("GET", `/users/${alice.user.id}/profile`, B);
const prof = r.json.user ?? r.json;
check(prof.cosmetics?.avatar_decoration?.style === "phoenix-wings", "others see the decoration");
r = await call("POST", `/shop/items/${wings.id}/purchase`, A, {});
check(r.status === 409, "can't buy an item twice");

// Gifts
r = await call("POST", `/shop/items/${nova.id}/purchase`, A, { gift_to: bob.user.id, note: "for you" });
check(r.json.completed, "gift Supernova to Bob");
r = await call("GET", "/users/@me/gifts", B);
const gift = r.json.received[0];
check(gift?.item?.id === nova.id && gift.note === "for you", "Bob sees the gift");
r = await call("POST", `/gifts/${gift.code}/claim`, A);
check(r.status === 403, "only Bob can claim it");
r = await call("POST", `/gifts/${gift.code}/claim`, B);
check(r.json.status === "claimed", "Bob claims the gift");
r = await call("GET", "/shop", B);
check(r.json.items.find((i) => i.id === nova.id)?.owned, "Bob owns Supernova");
r = await call("POST", "/billing/plus/gift", A, { months: 1 });
check(r.json.completed, "buy a Plus gift link");
const link = (await call("GET", "/users/@me/gifts", A)).json.sent.find((g) => g.kind === "plus" && g.status === "waiting");
r = await call("POST", `/gifts/${link.code}/claim`, B);
r = await call("GET", "/users/@me", B);
check(r.json.plus === true, "Bob claims a month of Plus from the link");
r = await call("POST", `/gifts/${link.code}/claim`, B);
check(r.status === 400, "a gift link works once");

// ---------- Marketplace ----------
const vip = (await call("POST", `/servers/${server.id}/roles`, A, { name: "VIP" })).json;
r = await call("POST", "/marketplace/listings", B, { server_id: server.id, kind: "paid_role", name: "VIP", price_cents: 500, role_id: vip.id });
check(r.status === 403, "only server managers can sell in a server");
r = await call("POST", "/marketplace/listings", A, { server_id: server.id, kind: "paid_role", name: "VIP", price_cents: 500, role_id: vip.id, interval: "month", unlock_text: "Welcome to VIP!" });
const listing = r.json;
check(listing.id && listing.kind === "paid_role", "create a monthly paid role listing");
r = await call("GET", `/marketplace?server_id=${server.id}`, B);
check(r.json.listings.length === 1 && !r.json.listings[0].owned && r.json.listings[0].unlock_text === undefined, "members see the listing (unlock text hidden)");
r = await call("POST", `/marketplace/listings/${listing.id}/purchase`, B);
check(r.json.completed, "Bob buys VIP");
r = await call("GET", `/servers/${server.id}/members`, A);
const bobMember = (r.json.members ?? r.json).find((m) => (m.user?.id ?? m.user_id) === bob.user.id);
check(bobMember?.roles?.includes(vip.id), "Bob gets the VIP role");
r = await call("GET", `/marketplace/listings/${listing.id}/entitlements?user_id=${bob.user.id}`, A);
check(r.json.entitled === true, "seller can check Bob's entitlement");
r = await call("GET", "/users/@me/entitlements", B);
check(r.json.entitlements[0]?.listing.unlock_text === "Welcome to VIP!", "Bob sees the unlock text");
r = await call("GET", "/users/@me/earnings", A);
check(r.json.pending_cents === 425 && r.json.available_cents === 0, "seller earns 85% ($4.25), held for now");
r = await call("POST", "/users/@me/payouts", A);
check(r.status === 400, "payout needs an account and an available balance");

// ---------- Cancelling ----------
r = await call("POST", `/billing/subscriptions/${plusSub.id}/cancel`, A, { cancel: true });
check(r.json.cancel_at_period_end === true, "cancel Plus at the end of the period");
r = await call("GET", "/users/@me", A);
check(r.json.plus === true, "Plus stays on until the period ends");

// ---------- Staff ----------
if (isOwner) {
  r = await call("GET", "/staff/revenue", O);
  check(r.json.enabled && r.json.plus_members >= 2 && r.json.last_30_days.length > 0, "staff revenue overview");
  r = await call("GET", "/staff/revenue", B);
  check(r.status === 403, "non-staff can't see revenue");
  r = await call("POST", `/staff/payments/${donation}/refund`, O);
  check(r.json.ok, "owner refunds Bob's donation");
  r = await call("POST", `/staff/users/${bob.user.id}/perks`, O, { flares: 2 });
  check(r.status === 400, "giving perks needs a reason");
  r = await call("POST", `/staff/users/${bob.user.id}/perks`, O, { flares: 2, reason: "contest prize" });
  check(r.json.ok, "owner gives Bob 2 Flares");
  r = await call("GET", "/users/@me/flares", B);
  check(r.json.flares.filter((f) => f.source === "staff").length === 2, "Bob has the 2 Flares");
  r = await call("GET", "/staff/shop/items", O);
  check(r.json.items.find((i) => i.id === wings.id)?.owners === 1, "staff see how many own each item");
  r = await call("POST", "/staff/shop/items", O, { name: "Winter Glow", kind: "nameplate", style: "frost", price_cents: 199, collection: "Winter" });
  check(r.json.sku?.startsWith("item-"), "staff add a Shop item");
} else {
  console.log("(staff checks skipped: run on a fresh database)");
}

console.log(fails ? `\n${fails} check(s) failed` : "\nAll billing checks passed");
process.exit(fails ? 1 : 0);
