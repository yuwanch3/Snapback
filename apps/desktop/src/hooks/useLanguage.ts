import { useCallback, useEffect, useState } from "react";
import type { Lang } from "../i18n";

const STORAGE_KEY = "snapback.lang";

export function detectLang(): Lang {
  try {
    const nav = navigator.language || "";
    return nav.toLowerCase().startsWith("id") ? "id" : "en";
  } catch {
    return "en";
  }
}

function readLang(): Lang {
  try {
    const value = window.localStorage.getItem(STORAGE_KEY);
    if (value === "id" || value === "en") return value;
  } catch {
    // Storage may be unavailable; fall back to the system language.
  }
  return detectLang();
}

export function useLanguage() {
  const [lang, setLangState] = useState<Lang>(readLang);

  useEffect(() => {
    document.documentElement.lang = lang;
    try {
      window.localStorage.setItem(STORAGE_KEY, lang);
    } catch {
      // Persisting the preference is best-effort.
    }
  }, [lang]);

  const setLang = useCallback((next: Lang) => setLangState(next), []);

  return { lang, setLang };
}
