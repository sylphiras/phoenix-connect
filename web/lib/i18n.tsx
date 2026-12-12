"use client";

import { IntlMessageFormat } from "intl-messageformat";
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import en from "./en.generated.json";

type Tree = { [k: string]: string | Tree };
type LocaleInfo = { code: string; rtl: boolean };

const LOCALE_KEY = "phoenix_locale";

function lookup(tree: Tree, key: string): string | undefined {
  let node: string | Tree | undefined = tree;
  for (const part of key.split(".")) {
    if (typeof node !== "object") return undefined;
    node = node[part];
  }
  return typeof node === "string" ? node : undefined;
}

interface I18n {
  locale: string;
  locales: LocaleInfo[];
  setLocale: (code: string) => void;
  /** t("common.chat.placeholder", { channel: "#general" }). Missing text falls back to English. */
  t: (key: string, values?: Record<string, unknown>) => string;
}

const Ctx = createContext<I18n | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocaleState] = useState("en");
  const [messages, setMessages] = useState<Tree>(en as Tree);
  const [locales, setLocales] = useState<LocaleInfo[]>([{ code: "en", rtl: false }]);

  useEffect(() => {
    fetch("/locales/index.json")
      .then((r) => r.json())
      .then((list: LocaleInfo[]) => {
        setLocales(list);
        const saved = localStorage.getItem(LOCALE_KEY);
        const wanted = [saved, ...navigator.languages, navigator.language].filter(Boolean) as string[];
        const match =
          wanted.map((w) => list.find((l) => l.code.toLowerCase() === w.toLowerCase())).find(Boolean) ??
          wanted.map((w) => list.find((l) => l.code === w.split("-")[0])).find(Boolean);
        if (match && match.code !== "en") setLocaleState(match.code);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    const info = locales.find((l) => l.code === locale);
    document.documentElement.lang = locale;
    document.documentElement.dir = info?.rtl ? "rtl" : "ltr";
    if (locale === "en") return setMessages(en as Tree);
    fetch(`/locales/${locale}.json`)
      .then((r) => r.json())
      .then(setMessages)
      .catch(() => setMessages(en as Tree));
  }, [locale, locales]);

  const cache = useMemo(() => new Map<string, IntlMessageFormat>(), [messages]);

  const t = useCallback(
    (key: string, values?: Record<string, unknown>) => {
      const fullKey = key;
      const text = lookup(messages, fullKey) ?? lookup(en as Tree, fullKey);
      if (text === undefined) return key;
      if (!values) return text;
      let fmt = cache.get(fullKey);
      if (!fmt) {
        try {
          fmt = new IntlMessageFormat(text, locale);
        } catch {
          return text;
        }
        cache.set(fullKey, fmt);
      }
      try {
        return String(fmt.format(values as Record<string, string>));
      } catch {
        return text;
      }
    },
    [messages, cache, locale],
  );

  const setLocale = useCallback((code: string) => {
    localStorage.setItem(LOCALE_KEY, code);
    setLocaleState(code);
  }, []);

  return <Ctx.Provider value={{ locale, locales, setLocale, t }}>{children}</Ctx.Provider>;
}

export function useT() {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useT outside I18nProvider");
  return ctx;
}
