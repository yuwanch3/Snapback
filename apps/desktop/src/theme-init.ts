// Applies the saved theme and language before the first render so the window
// never flashes the wrong palette. Kept as an external module because the
// webview CSP does not allow inline scripts.

type ThemePref = "light" | "dark" | "system";

function read(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

const storedTheme = read("snapback.theme");
const pref: ThemePref = storedTheme === "light" || storedTheme === "dark" || storedTheme === "system" ? storedTheme : "system";

let prefersDark = false;
try {
  prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
} catch {
  prefersDark = false;
}

const dark = pref === "dark" || (pref === "system" && prefersDark);
const root = document.documentElement;
root.setAttribute("data-theme", dark ? "dark" : "light");
root.style.colorScheme = dark ? "dark" : "light";

const storedLang = read("snapback.lang");
const navLang = (navigator.language || "").toLowerCase();
const lang = storedLang === "id" || storedLang === "en" ? storedLang : navLang.startsWith("id") ? "id" : "en";
root.lang = lang;
