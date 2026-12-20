// Copies LiveKit's end-to-end encryption worker into public/, so encrypted calls can load it
// from this site (no bundler tricks needed).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const here = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const from = require.resolve("livekit-client/e2ee-worker").replace(/\.js$/, ".mjs");
const to = path.resolve(here, "../public/livekit-e2ee-worker.mjs");
fs.mkdirSync(path.dirname(to), { recursive: true });
fs.copyFileSync(from, to);
