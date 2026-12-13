// Phase 8 money helpers: is billing on, prices as text, and starting a checkout.
import { useEffect, useState } from "react";
import { api } from "./api";

export interface PaymentsInfo {
  enabled: boolean;
  test_mode: boolean;
}

let info: Promise<PaymentsInfo> | null = null;

/** Whether this Phoenix server takes payments (cached for the page's life). */
export function usePayments(): PaymentsInfo | null {
  const [v, setV] = useState<PaymentsInfo | null>(null);
  useEffect(() => {
    info ??= api<{ payments?: PaymentsInfo }>("GET", "/instance")
      .then((i) => i.payments ?? { enabled: false, test_mode: false })
      .catch(() => ({ enabled: false, test_mode: false }));
    let live = true;
    info.then((p) => live && setV(p));
    return () => {
      live = false;
    };
  }, []);
  return v;
}

export function money(cents: number, currency = "usd", locale?: string): string {
  try {
    return new Intl.NumberFormat(locale, { style: "currency", currency: currency.toUpperCase() }).format(cents / 100);
  } catch {
    return `${(cents / 100).toFixed(2)} ${currency.toUpperCase()}`;
  }
}

export interface Checkout {
  payment_id?: string;
  url?: string;
  completed: boolean;
}

/** Follow a checkout: go to the payment page, or report that it's already done. */
export function followCheckout(c: Checkout): boolean {
  if (c.url) {
    window.location.assign(c.url);
    return false;
  }
  return c.completed;
}

/** After coming back from checkout: ?billing=done|cancelled&payment=<id>. Reads and clears it. */
export function takeCheckoutReturn(): { result: "done" | "cancelled"; payment: string | null } | null {
  if (typeof window === "undefined") return null;
  const q = new URLSearchParams(window.location.search);
  const result = q.get("billing");
  if (result !== "done" && result !== "cancelled") return null;
  const payment = q.get("payment");
  q.delete("billing");
  q.delete("payment");
  const rest = q.toString();
  window.history.replaceState(null, "", window.location.pathname + (rest ? `?${rest}` : ""));
  return { result, payment };
}
