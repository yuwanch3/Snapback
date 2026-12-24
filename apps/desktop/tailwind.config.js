/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        sans: ["'Segoe UI'", "system-ui", "-apple-system", "sans-serif"],
        mono: ["'Cascadia Code'", "Consolas", "monospace"],
      },
      colors: {
        bg: "var(--bg)",
        panel: "var(--panel)",
        sel: "var(--sel)",
        line: "var(--line)",
        line2: "var(--line2)",
        fg: "var(--fg)",
        muted: "var(--muted)",
        accent: "var(--accent)",
        "accent-text": "var(--accent-text)",
        "on-accent": "var(--on-accent)",
        add: "var(--add)",
        mod: "var(--mod)",
        del: "var(--del)",
        "add-bg": "var(--add-bg)",
        "del-bg": "var(--del-bg)",
        hunk: "var(--hunk)",
      },
      fontSize: {
        "2xs": ["11px", "16px"],
        xs: ["12px", "16px"],
        sm: ["13px", "18px"],
        xl: ["18px", "24px"],
        "2xl": ["26px", "32px"],
      },
    },
  },
  plugins: [],
};
