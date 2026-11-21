/** @type {import('tailwindcss').Config} */
export default {
  content: {
    relative: true,
    files: ["./ui/index.html", "./ui/src/**/*.{ts,tsx}"],
  },
  theme: {
    extend: {
      colors: {
        canvas: "#10151a",
        header: "#141c23",
        surface: "#18222b",
        raised: "#202d38",
        line: "#32424e",
        muted: "#aab9c4",
        ink: "#edf5f8",
        accent: "#80ddca",
        "accent-hover": "#a8ebdb",
        "accent-surface": "#203b3b",
        "on-accent": "#102822",
        success: "#b9d78e",
        warning: "#f1c982",
        danger: "#f0a9a0",
      },
      fontFamily: {
        sans: ['"PingFang SC"', '"Microsoft YaHei UI"', '"Segoe UI"', "system-ui", "sans-serif"],
        mono: ['"SF Mono"', "Consolas", '"Liberation Mono"', "monospace"],
      },
      spacing: {
        gutter: "clamp(1rem, 4vw, 2.75rem)",
      },
      maxWidth: {
        workspace: "77.5rem",
      },
      gridTemplateColumns: {
        posters: "repeat(auto-fill, minmax(min(100%, 7rem), 1fr))",
        "posters-wide": "repeat(auto-fill, minmax(min(100%, 9.5rem), 1fr))",
        library: "repeat(auto-fill, minmax(min(100%, 5.75rem), 1fr))",
        "library-wide": "repeat(auto-fill, minmax(min(100%, 8.25rem), 1fr))",
        credits: "repeat(auto-fill, minmax(min(100%, 4.875rem), 1fr))",
        "credits-wide": "repeat(auto-fill, minmax(min(100%, 6.125rem), 1fr))",
      },
    },
  },
};
