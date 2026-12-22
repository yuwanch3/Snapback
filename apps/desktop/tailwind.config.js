/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        sans: [
          "Inter",
          "Segoe UI",
          "system-ui",
          "-apple-system",
          "sans-serif",
        ],
        mono: ["JetBrains Mono", "Cascadia Code", "Consolas", "monospace"],
      },
      colors: {
        ink: {
          950: "#0b0f14",
          900: "#10161d",
          850: "#141c25",
          800: "#1a2430",
          700: "#26323f",
          600: "#37485a",
          400: "#8ea0b5",
          300: "#b6c4d4",
          100: "#e8eef5",
        },
        mint: {
          400: "#4ade9c",
          500: "#2fc684",
          600: "#1ea46b",
        },
        amber: {
          400: "#fbbf5a",
          500: "#f0a43a",
        },
      },
      boxShadow: {
        panel: "0 18px 48px -20px rgba(0, 0, 0, 0.65)",
      },
    },
  },
  plugins: [],
};
