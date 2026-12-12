// Merges ../locales/<lang>/*.json (plus ../locales/overrides/<lang>/) into
// public/locales/<lang>.json, so new languages need no code changes.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.resolve(here, "../../locales");
const out = path.resolve(here, "../public/locales");
const RTL = new Set(["ar", "he", "fa", "ur", "ps", "yi"]);

function deepMerge(a, b) {
  for (const [k, v] of Object.entries(b)) {
    a[k] = v && typeof v === "object" && !Array.isArray(v) ? deepMerge(a[k] ?? {}, v) : v;
  }
  return a;
}

function readDir(dir) {
  const merged = {};
  if (!fs.existsSync(dir)) return merged;
  for (const f of fs.readdirSync(dir).filter((f) => f.endsWith(".json")).sort()) {
    const ns = f.replace(/\.json$/, "");
    merged[ns] = deepMerge(merged[ns] ?? {}, JSON.parse(fs.readFileSync(path.join(dir, f), "utf8")));
  }
  return merged;
}

fs.mkdirSync(out, { recursive: true });
const langs = fs
  .readdirSync(src, { withFileTypes: true })
  .filter((d) => d.isDirectory() && d.name !== "overrides")
  .map((d) => d.name)
  .sort();
const index = [];
for (const lang of langs) {
  const data = deepMerge(readDir(path.join(src, lang)), readDir(path.join(src, "overrides", lang)));
  fs.writeFileSync(path.join(out, `${lang}.json`), JSON.stringify(data));
  index.push({ code: lang, rtl: RTL.has(lang.split("-")[0]) });
}
fs.writeFileSync(path.join(out, "index.json"), JSON.stringify(index));
// English is bundled into the app as the fallback.
fs.writeFileSync(path.resolve(here, "../lib/en.generated.json"), fs.readFileSync(path.join(out, "en.json")));
console.log(`locales: ${langs.join(", ")}`);
