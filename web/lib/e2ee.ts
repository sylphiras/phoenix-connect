"use client";

// End-to-end encryption for DMs, group DMs, and calls (WebCrypto only, no extra libraries).
//
// Every browser or app is a "device" with two P-256 key pairs: ECDH for receiving message keys
// and ECDSA for signing. Private keys are created non-extractable and kept in IndexedDB, so
// they never leave this device and not even this page's code can read them out.
//
// Sending: a fresh AES-256-GCM key encrypts the message; that key is then wrapped for every device
// in the chat (including my other devices) with an ephemeral ECDH key + HKDF, and the whole
// envelope is signed by my device. The server stores the envelope and can't read it.
// See docs/e2ee.md.

import { api, ApiError } from "./api";
import type { Message } from "./types";

export interface Device {
  id: string;
  user_id: string;
  name?: string;
  identity_key: string;
  signing_key: string;
  created_at: string;
  last_seen_at?: string;
}

export interface Envelope {
  v: 1;
  sender_device: string;
  iv: string;
  ct: string;
  epk: string;
  keys: Record<string, string>;
  sig: string;
}

/** What goes inside the encryption. */
export interface Payload {
  /** Message text. */
  t?: string;
  /** Files, each encrypted with its own key before upload. */
  files?: EncryptedFile[];
  /** A call key (calls only). */
  call_key?: string;
  /** Asking someone in the call for the call key. */
  call_key_request?: boolean;
}

export interface EncryptedFile {
  /** Attachment id of the encrypted upload. */
  id: string;
  name: string;
  type: string;
  size: number;
  key: string;
  iv: string;
}

export type Decrypted =
  | { status: "ok"; payload: Payload; verified: boolean }
  | { status: "pending" }
  | { status: "not_for_device" }
  | { status: "failed" };

interface StoredDevice {
  userId: string;
  deviceId: string;
  ecdh: CryptoKeyPair;
  sign: CryptoKeyPair;
  identityKey: string;
  signingKey: string;
}

const enc = new TextEncoder();
const dec = new TextDecoder();
const ECDH = { name: "ECDH", namedCurve: "P-256" } as const;
const ECDSA = { name: "ECDSA", namedCurve: "P-256" } as const;

export function b64(buf: ArrayBuffer | Uint8Array): string {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  let s = "";
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s);
}

export function unb64(s: string): Uint8Array<ArrayBuffer> {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

const supported = () => typeof window !== "undefined" && !!window.crypto?.subtle && !!window.indexedDB;

/* ---------- Key storage (IndexedDB) ---------- */

function db(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open("phoenix-e2ee", 1);
    req.onupgradeneeded = () => req.result.createObjectStore("devices", { keyPath: "userId" });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function idb<T>(mode: IDBTransactionMode, fn: (s: IDBObjectStore) => IDBRequest): Promise<T> {
  const d = await db();
  return new Promise((resolve, reject) => {
    const req = fn(d.transaction("devices", mode).objectStore("devices"));
    req.onsuccess = () => resolve(req.result as T);
    req.onerror = () => reject(req.error);
  });
}

let current: StoredDevice | null = null;
let ready: Promise<StoredDevice | null> | null = null;

function deviceName(): string {
  const ua = navigator.userAgent;
  const browser = /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "Browser";
  const os = /Windows/.test(ua) ? "Windows" : /Android/.test(ua) ? "Android" : /iPhone|iPad/.test(ua) ? "iOS" : /Mac OS/.test(ua) ? "macOS" : /Linux/.test(ua) ? "Linux" : "";
  return os ? `${browser} on ${os}` : browser;
}

async function createDevice(userId: string): Promise<StoredDevice> {
  const ecdh = (await crypto.subtle.generateKey(ECDH, false, ["deriveBits"])) as CryptoKeyPair;
  const sign = (await crypto.subtle.generateKey(ECDSA, false, ["sign", "verify"])) as CryptoKeyPair;
  const identityKey = b64(await crypto.subtle.exportKey("raw", ecdh.publicKey));
  const signingKey = b64(await crypto.subtle.exportKey("raw", sign.publicKey));
  const d = await api<Device>("POST", "/users/@me/devices", { name: deviceName(), identity_key: identityKey, signing_key: signingKey });
  const stored: StoredDevice = { userId, deviceId: d.id, ecdh, sign, identityKey, signingKey };
  await idb("readwrite", (s) => s.put(stored));
  return stored;
}

/** Make sure this browser has device keys for the signed-in account. Safe to call often. */
export function ensureDevice(userId: string): Promise<StoredDevice | null> {
  if (!supported()) return Promise.resolve(null);
  if (current?.userId === userId) return Promise.resolve(current);
  if (ready) return ready;
  ready = (async () => {
    try {
      let d = await idb<StoredDevice | undefined>("readonly", (s) => s.get(userId));
      if (d) {
        try {
          await api("PUT", `/users/@me/devices/${d.deviceId}`);
        } catch (e) {
          // The device was removed (from another device, or by logging out everywhere): start over.
          if (e instanceof ApiError && e.status === 404) d = undefined;
        }
      }
      current = d ?? (await createDevice(userId));
      return current;
    } catch {
      return null;
    } finally {
      ready = null;
    }
  })();
  return ready;
}

export function myDeviceId(): string | null {
  return current?.deviceId ?? null;
}

/** Forget this device's keys (after it was removed from the account). */
export async function forgetDevice(userId: string) {
  current = null;
  decrypted.clear();
  await idb("readwrite", (s) => s.delete(userId)).catch(() => {});
}

/* ---------- Device lists ---------- */

const channelDevices = new Map<string, Promise<Device[]>>();

export function devicesFor(channelId: string, fresh = false): Promise<Device[]> {
  if (fresh || !channelDevices.has(channelId)) {
    const p = api<Device[]>("GET", `/channels/${channelId}/devices`);
    channelDevices.set(channelId, p);
    p.catch(() => channelDevices.delete(channelId));
  }
  return channelDevices.get(channelId)!;
}

/** Someone's devices changed: fetch keys again next time. */
export function devicesChanged() {
  channelDevices.clear();
  userDevices.clear();
  // Messages that failed to verify may verify now.
  for (const [k, v] of decrypted) if (v.status === "ok" && !v.verified) decrypted.delete(k);
  notify();
}

const userDevices = new Map<string, Promise<Device[]>>();
export function devicesOfUser(userId: string): Promise<Device[]> {
  if (!userDevices.has(userId)) {
    const p = api<Device[]>("GET", `/users/${userId}/devices`);
    userDevices.set(userId, p);
    p.catch(() => userDevices.delete(userId));
  }
  return userDevices.get(userId)!;
}

/* ---------- Encrypt and decrypt ---------- */

async function wrapKeyFor(sharedBits: ArrayBuffer, deviceId: string): Promise<CryptoKey> {
  const base = await crypto.subtle.importKey("raw", sharedBits, "HKDF", false, ["deriveKey"]);
  return crypto.subtle.deriveKey(
    { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: enc.encode(`phoenix-e2ee-v1|${deviceId}`) },
    base,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

function signedBytes(channelId: string, e: Omit<Envelope, "sig">): Uint8Array {
  const keys = Object.keys(e.keys)
    .sort()
    .map((k) => `${k}=${e.keys[k]}`)
    .join(",");
  return enc.encode(`phoenix-e2ee-v1|${channelId}|${e.sender_device}|${e.epk}|${e.iv}|${e.ct}|${keys}`);
}

/** Encrypt something for every device in a chat. */
export async function encryptFor(channelId: string, payload: Payload, me: string): Promise<Envelope> {
  const dev = await ensureDevice(me);
  if (!dev) throw new Error("This browser can't do end-to-end encryption.");
  let devices = await devicesFor(channelId);
  if (!devices.some((d) => d.id === dev.deviceId)) devices = await devicesFor(channelId, true);
  const key = crypto.getRandomValues(new Uint8Array(32));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const aes = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["encrypt"]);
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, aes, enc.encode(JSON.stringify(payload)));
  const eph = (await crypto.subtle.generateKey(ECDH, true, ["deriveBits"])) as CryptoKeyPair;
  const keys: Record<string, string> = {};
  for (const d of devices) {
    try {
      const pub = await crypto.subtle.importKey("raw", unb64(d.identity_key), ECDH, false, []);
      const bits = await crypto.subtle.deriveBits({ name: "ECDH", public: pub }, eph.privateKey, 256);
      const wrap = await wrapKeyFor(bits, d.id);
      const wiv = crypto.getRandomValues(new Uint8Array(12));
      const wrapped = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv: wiv }, wrap, key));
      const both = new Uint8Array(12 + wrapped.length);
      both.set(wiv);
      both.set(wrapped, 12);
      keys[d.id] = b64(both);
    } catch {
      // A broken key on someone's device shouldn't stop the message for everyone else.
    }
  }
  const body = {
    v: 1 as const,
    sender_device: dev.deviceId,
    iv: b64(iv),
    ct: b64(ct),
    epk: b64(await crypto.subtle.exportKey("raw", eph.publicKey)),
    keys,
  };
  const sig = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, dev.sign.privateKey, signedBytes(channelId, body) as Uint8Array<ArrayBuffer>);
  return { ...body, sig: b64(sig) };
}

/** Decrypt an envelope sent by `authorId` in `channelId`. */
export async function decryptEnvelope(channelId: string, authorId: string, e: Envelope, me: string): Promise<Decrypted> {
  const dev = await ensureDevice(me);
  if (!dev) return { status: "failed" };
  const wrapped = e.keys?.[dev.deviceId];
  if (!wrapped) return { status: "not_for_device" };
  try {
    const epk = await crypto.subtle.importKey("raw", unb64(e.epk), ECDH, false, []);
    const bits = await crypto.subtle.deriveBits({ name: "ECDH", public: epk }, dev.ecdh.privateKey, 256);
    const wrap = await wrapKeyFor(bits, dev.deviceId);
    const raw = unb64(wrapped);
    const key = await crypto.subtle.decrypt({ name: "AES-GCM", iv: raw.slice(0, 12) }, wrap, raw.slice(12));
    const aes = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["decrypt"]);
    const pt = await crypto.subtle.decrypt({ name: "AES-GCM", iv: unb64(e.iv) }, aes, unb64(e.ct));
    const payload = JSON.parse(dec.decode(pt)) as Payload;
    // Check the signature against the sender's published device key.
    let verified = false;
    try {
      const devices = await devicesFor(channelId);
      let sender = devices.find((d) => d.id === e.sender_device);
      if (!sender) sender = (await devicesOfUser(authorId)).find((d) => d.id === e.sender_device);
      if (sender && sender.user_id === authorId) {
        const pub = await crypto.subtle.importKey("raw", unb64(sender.signing_key), ECDSA, false, ["verify"]);
        const { sig, ...rest } = e;
        verified = await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, pub, unb64(sig), signedBytes(channelId, rest) as Uint8Array<ArrayBuffer>);
      }
    } catch {}
    return { status: "ok", payload, verified };
  } catch {
    return { status: "failed" };
  }
}

/* ---------- Decrypted message cache, for React ---------- */

const decrypted = new Map<string, Decrypted>();
const inflight = new Set<string>();
const listeners = new Set<() => void>();
let version = 0;
function notify() {
  version++;
  listeners.forEach((l) => l());
}
export function subscribe(l: () => void) {
  listeners.add(l);
  return () => void listeners.delete(l);
}
export function cacheVersion() {
  return version;
}

function cacheKey(m: Message) {
  return `${m.id}:${m.edited_at ?? ""}`;
}

/** The decrypted message, starting decryption if needed. */
export function decryptedMessage(m: Message, me: string | undefined): Decrypted {
  if (!m.e2ee || !me) return { status: "failed" };
  const k = cacheKey(m);
  const hit = decrypted.get(k);
  if (hit) return hit;
  if (!inflight.has(k)) {
    inflight.add(k);
    decryptEnvelope(m.channel_id, m.author?.id ?? "", m.e2ee, me)
      .then((r) => decrypted.set(k, r))
      .catch(() => decrypted.set(k, { status: "failed" }))
      .finally(() => {
        inflight.delete(k);
        notify();
      });
  }
  return { status: "pending" };
}

/** Plain text of an encrypted message if it's already decrypted (for reply previews, reports). */
export function plainText(m: Message): string | null {
  if (!m.e2ee) return m.content;
  const hit = decrypted.get(cacheKey(m));
  return hit?.status === "ok" ? (hit.payload.t ?? "") : null;
}

/* ---------- Files ---------- */

export async function encryptFile(file: File): Promise<{ blob: Blob; key: string; iv: string }> {
  const key = crypto.getRandomValues(new Uint8Array(32));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const aes = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["encrypt"]);
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, aes, await file.arrayBuffer());
  return { blob: new Blob([ct], { type: "application/octet-stream" }), key: b64(key), iv: b64(iv) };
}

const fileUrls = new Map<string, Promise<string>>();
/** Download and decrypt a file; returns an object URL. */
export function decryptFile(url: string, f: EncryptedFile): Promise<string> {
  if (!fileUrls.has(f.id)) {
    const p = (async () => {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`download failed (${res.status})`);
      const aes = await crypto.subtle.importKey("raw", unb64(f.key), "AES-GCM", false, ["decrypt"]);
      const pt = await crypto.subtle.decrypt({ name: "AES-GCM", iv: unb64(f.iv) }, aes, await res.arrayBuffer());
      return URL.createObjectURL(new Blob([pt], { type: f.type || "application/octet-stream" }));
    })();
    fileUrls.set(f.id, p);
    p.catch(() => fileUrls.delete(f.id));
  }
  return fileUrls.get(f.id)!;
}

/* ---------- Safety numbers ---------- */

async function fingerprint(userId: string, devices: Device[]): Promise<string> {
  const keys = devices.map((d) => d.identity_key + d.signing_key).sort().join("|");
  let data = enc.encode(`phoenix-safety-v1|${userId}|${keys}`);
  // Iterated hashing makes it costly to search for keys with a look-alike number.
  for (let i = 0; i < 1024; i++) data = new Uint8Array(await crypto.subtle.digest("SHA-512", data));
  let out = "";
  for (let i = 0; i < 6; i++) {
    const n = ((data[i * 5] * 2 ** 32 + data[i * 5 + 1] * 2 ** 24 + data[i * 5 + 2] * 2 ** 16 + data[i * 5 + 3] * 2 ** 8 + data[i * 5 + 4]) % 100000);
    out += n.toString().padStart(5, "0");
  }
  return out;
}

/** The 60-digit safety number for me and another person: both see the same number. */
export async function safetyNumber(meId: string, otherId: string): Promise<string> {
  const [mine, theirs] = await Promise.all([devicesOfUser(meId), devicesOfUser(otherId)]);
  const a = await fingerprint(meId, mine);
  const b = await fingerprint(otherId, theirs);
  const joined = BigInt(meId) < BigInt(otherId) ? a + b : b + a;
  return joined.match(/.{5}/g)!.join(" ");
}

const VERIFIED_KEY = "phoenix_verified";
type VerifiedMap = Record<string, string>;
function verifiedMap(meId: string): VerifiedMap {
  try {
    return JSON.parse(localStorage.getItem(`${VERIFIED_KEY}_${meId}`) ?? "{}");
  } catch {
    return {};
  }
}
/** Remember that I compared safety numbers with this person (kept only on this device). */
export function setVerified(meId: string, otherId: string, number: string | null) {
  const m = verifiedMap(meId);
  if (number) m[otherId] = number;
  else delete m[otherId];
  localStorage.setItem(`${VERIFIED_KEY}_${meId}`, JSON.stringify(m));
  notify();
}
/** "verified", "changed" (their keys changed since I verified), or "unverified". */
export function verifiedState(meId: string, otherId: string, current: string): "verified" | "changed" | "unverified" {
  const saved = verifiedMap(meId)[otherId];
  if (!saved) return "unverified";
  return saved === current ? "verified" : "changed";
}

/* ---------- Call keys (end-to-end encrypted calls) ---------- */

const callKeys = new Map<string, Uint8Array>();
const callKeyWaiters = new Map<string, ((k: Uint8Array) => void)[]>();

export function getCallKey(channelId: string) {
  return callKeys.get(channelId) ?? null;
}

function setCallKey(channelId: string, key: Uint8Array) {
  callKeys.set(channelId, key);
  callKeyWaiters.get(channelId)?.forEach((w) => w(key));
  callKeyWaiters.delete(channelId);
}

async function sendSignal(channelId: string, payload: Payload, me: string, to?: string[]) {
  const env = await encryptFor(channelId, payload, me);
  await api("POST", `/channels/${channelId}/e2ee/signal`, { payload: env, to: to ?? [] });
}

/**
 * Get the key for a call: ask whoever is already in it, or start a new one.
 * `othersInCall` is true when someone is already connected.
 */
export async function callKeyFor(channelId: string, me: string, othersInCall: boolean): Promise<Uint8Array> {
  const have = callKeys.get(channelId);
  if (have && othersInCall) return have;
  if (othersInCall) {
    const wait = new Promise<Uint8Array>((resolve, reject) => {
      callKeyWaiters.set(channelId, [...(callKeyWaiters.get(channelId) ?? []), resolve]);
      setTimeout(() => reject(new Error("Nobody in the call sent the encryption key. Try again in a moment.")), 8000);
    });
    await sendSignal(channelId, { call_key_request: true }, me);
    return wait;
  }
  const key = crypto.getRandomValues(new Uint8Array(32));
  setCallKey(channelId, key);
  await sendSignal(channelId, { call_key: b64(key) }, me).catch(() => {});
  return key;
}

/** Handle an E2EE_SIGNAL event. `inCall` is the channel I'm connected to, if any. */
export async function onSignal(d: { channel_id: string; user_id: string; payload: Envelope }, me: string, inCall: string | null) {
  if (d.user_id === me && d.payload.sender_device === myDeviceId()) return;
  const r = await decryptEnvelope(d.channel_id, d.user_id, d.payload, me);
  if (r.status !== "ok" || !r.verified) return;
  if (r.payload.call_key) setCallKey(d.channel_id, unb64(r.payload.call_key));
  if (r.payload.call_key_request && inCall === d.channel_id) {
    const key = callKeys.get(d.channel_id);
    if (key) await sendSignal(d.channel_id, { call_key: b64(key) }, me, [d.user_id]).catch(() => {});
  }
}

export function forgetCallKey(channelId: string) {
  callKeys.delete(channelId);
}
