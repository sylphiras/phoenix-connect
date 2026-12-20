// Passkeys (WebAuthn) in the browser. The server sends options with base64url strings; the
// browser API wants ArrayBuffers, and its answer goes back as base64url again.
import { api } from "./api";

const toBuf = (s: string): ArrayBuffer => {
  const b64 = s.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((s.length + 3) % 4);
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out.buffer;
};

const toB64 = (buf: ArrayBuffer | null | undefined): string | null => {
  if (!buf) return null;
  let s = "";
  new Uint8Array(buf).forEach((b) => (s += String.fromCharCode(b)));
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};

export function passkeysSupported(): boolean {
  return typeof window !== "undefined" && !!window.PublicKeyCredential && !!navigator.credentials;
}

/** Friendly message for the errors browsers throw when the person cancels or nothing matches. */
export function passkeyError(e: unknown): string | null {
  const name = (e as { name?: string })?.name;
  if (name === "NotAllowedError" || name === "AbortError") return null; // cancelled
  if (name === "InvalidStateError") return "This device already has a passkey for your account.";
  if (name === "SecurityError") return "Passkeys need this site to be opened at its usual address over HTTPS.";
  return (e as Error)?.message ?? String(e);
}

interface Options {
  challenge_id: string;
  public_key: any;
}

/** Ask the browser for a passkey and sign in with it. Returns the new session's token. */
export async function signInWithPasskey(): Promise<{ token: string } | null> {
  const opts = await api<Options>("POST", "/auth/passkeys/options", {});
  const pk = opts.public_key;
  const cred = (await navigator.credentials.get({
    publicKey: { ...pk, challenge: toBuf(pk.challenge), allowCredentials: [] },
  })) as PublicKeyCredential | null;
  if (!cred) return null;
  const r = cred.response as AuthenticatorAssertionResponse;
  return api<{ token: string }>("POST", "/auth/passkeys/login", {
    challenge_id: opts.challenge_id,
    credential: {
      id: toB64(cred.rawId),
      response: {
        clientDataJSON: toB64(r.clientDataJSON),
        authenticatorData: toB64(r.authenticatorData),
        signature: toB64(r.signature),
        userHandle: toB64(r.userHandle),
      },
    },
  });
}

export interface Passkey {
  id: string;
  name: string;
  created_at: string;
  last_used_at: string | null;
}

/** Make a new passkey on this device and save it to the account. */
export async function addPasskey(password: string, name: string): Promise<Passkey | null> {
  const opts = await api<Options>("POST", "/users/@me/passkeys/options", { password });
  const pk = opts.public_key;
  const cred = (await navigator.credentials.create({
    publicKey: {
      ...pk,
      challenge: toBuf(pk.challenge),
      user: { ...pk.user, id: toBuf(pk.user.id) },
      excludeCredentials: (pk.excludeCredentials ?? []).map((c: { id: string; type: "public-key" }) => ({ ...c, id: toBuf(c.id) })),
    },
  })) as PublicKeyCredential | null;
  if (!cred) return null;
  const r = cred.response as AuthenticatorAttestationResponse;
  return api<Passkey>("POST", "/users/@me/passkeys", {
    challenge_id: opts.challenge_id,
    name,
    credential: {
      id: toB64(cred.rawId),
      response: { clientDataJSON: toB64(r.clientDataJSON), attestationObject: toB64(r.attestationObject) },
    },
  });
}

/** A name for a new passkey, from the browser and OS. */
export function guessDeviceName(): string {
  const ua = navigator.userAgent;
  const os = /iPhone|iPad/.test(ua) ? "iPhone or iPad" : /Android/.test(ua) ? "Android" : /Mac/.test(ua) ? "Mac" : /Windows/.test(ua) ? "Windows" : /Linux/.test(ua) ? "Linux" : "this device";
  const browser = /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "";
  return browser ? `${browser} on ${os}` : os;
}
