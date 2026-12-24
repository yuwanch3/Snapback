import { createContext, useContext, useMemo, type ReactNode } from "react";
import { id, type T } from "./id";
import { en } from "./en";

export type { T };
export type Lang = "id" | "en";

const DICT: Record<Lang, T> = { id, en };

interface I18nContextValue {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: T;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export function I18nProvider({
  lang,
  setLang,
  children,
}: {
  lang: Lang;
  setLang: (lang: Lang) => void;
  children: ReactNode;
}) {
  const value = useMemo(() => ({ lang, setLang, t: DICT[lang] }), [lang, setLang]);
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  const value = useContext(I18nContext);
  if (!value) throw new Error("useI18n must be used inside I18nProvider");
  return value;
}

export function useT(): T {
  return useI18n().t;
}
