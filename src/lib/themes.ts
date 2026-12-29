export type ThemePref =
  | "system"
  | "light"
  | "paper"
  | "solarized-light"
  | "sage"
  | "sepia"
  | "dark"
  | "nord"
  | "dracula"
  | "gruvbox-dark"
  | "high-contrast";

export interface ThemeMeta {
  id: ThemePref;
  label: string;
  polarity: "system" | "light" | "dark";
  swatch: {
    sidebar: string;
    reader: string;
    text: string;
    accent: string;
  };
}

export const THEMES: ReadonlyArray<ThemeMeta> = [
  {
    id: "system",
    label: "System",
    polarity: "system",
    swatch: {
      sidebar: "#e6e6e9",
      reader: "#ffffff",
      text: "#1d1d1f",
      accent: "#0a5fd1",
    },
  },
  {
    id: "light",
    label: "Light",
    polarity: "light",
    swatch: {
      sidebar: "#f2f2f3",
      reader: "#ffffff",
      text: "#1d1d1f",
      accent: "#0a5fd1",
    },
  },
  {
    id: "paper",
    label: "Paper",
    polarity: "light",
    swatch: {
      sidebar: "#ece8e1",
      reader: "#faf8f5",
      text: "#1f1d1b",
      accent: "#1d5a96",
    },
  },
  {
    id: "solarized-light",
    label: "Solarized",
    polarity: "light",
    swatch: {
      sidebar: "#eee8d5",
      reader: "#fdf6e3",
      text: "#3b4b52",
      accent: "#268bd2",
    },
  },
  {
    id: "sage",
    label: "Sage",
    polarity: "light",
    swatch: {
      sidebar: "#e4eae4",
      reader: "#f4f7f4",
      text: "#1d261f",
      accent: "#2e6f4e",
    },
  },
  {
    id: "sepia",
    label: "Sepia",
    polarity: "light",
    swatch: {
      sidebar: "#e6dcc8",
      reader: "#f7f1e3",
      text: "#3b2f1e",
      accent: "#8c4a12",
    },
  },
  {
    id: "dark",
    label: "Dark",
    polarity: "dark",
    swatch: {
      sidebar: "#28282b",
      reader: "#1e1e20",
      text: "#ececee",
      accent: "#7ab0ff",
    },
  },
  {
    id: "nord",
    label: "Nord",
    polarity: "dark",
    swatch: {
      sidebar: "#242933",
      reader: "#2e3440",
      text: "#e5e9f0",
      accent: "#88c0d0",
    },
  },
  {
    id: "dracula",
    label: "Dracula",
    polarity: "dark",
    swatch: {
      sidebar: "#191a21",
      reader: "#21222c",
      text: "#f1f2f6",
      accent: "#a78bfa",
    },
  },
  {
    id: "gruvbox-dark",
    label: "Gruvbox",
    polarity: "dark",
    swatch: {
      sidebar: "#1d2021",
      reader: "#282828",
      text: "#ebdbb2",
      accent: "#d79921",
    },
  },
  {
    id: "high-contrast",
    label: "Contrast",
    polarity: "dark",
    swatch: {
      sidebar: "#111111",
      reader: "#000000",
      text: "#ffffff",
      accent: "#66b3ff",
    },
  },
];

const THEME_MAP = new Map<string, ThemeMeta>(THEMES.map((t) => [t.id, t]));

export function isThemePref(value: unknown): value is ThemePref {
  return typeof value === "string" && THEME_MAP.has(value);
}

export function isDarkTheme(mode: ThemePref, systemIsDark: boolean): boolean {
  const meta = THEME_MAP.get(mode);
  if (!meta || meta.polarity === "system") return systemIsDark;
  return meta.polarity === "dark";
}
