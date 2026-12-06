// LUNA GUI themes (approach A): CSS-variable theme + `data-theme`, built-ins +
// custom token overrides, optional transparent background. Pure logic is
// separate from DOM application for testability. No panic; corrupt input falls
// back to `luna`.

export type ThemeName = "luna" | "dark" | "custom";

export interface CustomTheme {
  bg?: string;
  surface?: string;
  raised?: string;
  ink?: string;
  ink2?: string;
  muted?: string;
  line?: string;
  accent?: string;
  accentInk?: string;
  accentSoft?: string;
  warnBg?: string;
  warnInk?: string;
  ok?: string;
  bad?: string;
  paused?: string;
  radius?: string;
  radiusSm?: string;
  font?: string;
}

export interface ThemeState {
  name: ThemeName;
  custom: CustomTheme;
  /** Background transparency 0-100 (%). 0 = opaque, 100 = fully transparent. */
  transparencyPct: number;
  /** Background blur 0-100 (%). 0 = no blur, 100 = max blur (MAX_BLUR_PX). */
  blurPct: number;
}

export const LUNA_LIGHT: CustomTheme = {
  bg: "#f4f3ef", surface: "#ffffff", raised: "#faf9f6",
  ink: "#0c0f1a", ink2: "#4a4f5e", muted: "#6a7080", line: "rgba(12, 15, 26, 0.10)",
  accent: "#1a2247", accentInk: "#f6e9c8", accentSoft: "rgba(26, 34, 71, 0.10)",
  warnBg: "#f6e3df", warnInk: "#8a2f23", ok: "#2e7d54", bad: "#b3261e", paused: "#b08a3e",
  radius: "10px", radiusSm: "7px", font: 'system-ui, "Segoe UI", sans-serif',
};

export const LUNA_DARK: CustomTheme = {
  bg: "#0c0f1a", surface: "#141829", raised: "#1a2033",
  ink: "#f4f3ef", ink2: "#c9cde0", muted: "#8e98ac", line: "rgba(244, 243, 239, 0.12)",
  accent: "#d9b877", accentInk: "#0c0f1a", accentSoft: "rgba(217, 184, 119, 0.14)",
  warnBg: "#3a221c", warnInk: "#f0a598", ok: "#5fc089", bad: "#ef6a5e", paused: "#e0b866",
  radius: "10px", radiusSm: "7px", font: 'system-ui, "Segoe UI", sans-serif',
};

export const DEFAULT_THEME: ThemeState = { name: "luna", custom: {}, transparencyPct: 0, blurPct: 0 };

/** Max `backdrop-filter: blur()` length at 100% blur. */
export const MAX_BLUR_PX = 24;

// clamp a percentage 0..100; invalid -> 0.
export function clampPct(v: unknown): number {
  const n = typeof v === "number" ? v : typeof v === "string" && v.trim() !== "" ? Number(v) : NaN;
  if (!Number.isFinite(n)) return 0;
  return Math.min(100, Math.max(0, n));
}

// blur % (0..100) -> CSS length px (0..MAX_BLUR_PX).
export function blurPx(blurPct: number): number {
  return Math.round((clampPct(blurPct) / 100) * MAX_BLUR_PX);
}

// app background alpha (1 = opaque, 0 = transparent) from transparency %.
export function appAlpha(transparencyPct: number): number {
  return 1 - clampPct(transparencyPct) / 100;
}

// CSS custom property name per token.
const TOKEN_VAR: Record<keyof CustomTheme, string> = {
  bg: "--bg", surface: "--surface", raised: "--raised",
  ink: "--ink", ink2: "--ink-2", muted: "--muted", line: "--line",
  accent: "--accent", accentInk: "--accent-ink", accentSoft: "--accent-soft",
  warnBg: "--warn-bg", warnInk: "--warn-ink", ok: "--ok", bad: "--bad", paused: "--paused",
  radius: "--radius", radiusSm: "--radius-sm", font: "--font",
};

const CUSTOM_KEYS = Object.keys(TOKEN_VAR) as (keyof CustomTheme)[];

export function isThemeName(v: unknown): v is ThemeName {
  return v === "luna" || v === "dark" || v === "custom";
}

// Keep only known string keys; ignore junk. Never throws.
export function validateCustom(v: unknown): CustomTheme {
  if (!v || typeof v !== "object") return {};
  const src = v as Record<string, unknown>;
  const out: CustomTheme = {};
  for (const k of CUSTOM_KEYS) {
    const val = src[k];
    if (typeof val === "string" && val.length > 0 && val.length < 200) out[k] = val;
  }
  return out;
}

export function validateTheme(v: unknown): ThemeState {
  if (!v || typeof v !== "object") return { ...DEFAULT_THEME };
  const src = v as Record<string, unknown>;
  // backward-compatible: old `transparent:true` -> transparencyPct=100
  const legacyTransparent = src.transparent === true ? 100 : 0;
  const transparencyPct = src.transparencyPct !== undefined ? clampPct(src.transparencyPct) : legacyTransparent;
  return {
    name: isThemeName(src.name) ? src.name : "luna",
    custom: validateCustom(src.custom),
    transparencyPct,
    blurPct: clampPct(src.blurPct),
  };
}

// Pure: which CSS custom properties to set on the root. `custom` overrides
// the chosen built-in. transparent => app background transparent.
export function customProperties(state: ThemeState): Record<string, string> {
  const base = state.name === "dark" ? LUNA_DARK : LUNA_LIGHT;
  const merged = { ...base, ...validateCustom(state.custom) };
  const props: Record<string, string> = {};
  for (const k of CUSTOM_KEYS) {
    const val = merged[k];
    if (typeof val === "string") props[TOKEN_VAR[k]] = val;
  }
  // transparency % + blur %: applied as CSS custom props; keep `--bg` etc intact.
  props["--app-transparency"] = `${clampPct(state.transparencyPct)}%`;
  props["--app-alpha"] = `${appAlpha(state.transparencyPct)}`;
  props["--app-blur"] = `${blurPx(state.blurPct)}px`;
  props["--app-blur-pct"] = `${clampPct(state.blurPct)}%`;
  return props;
}

// `data-theme` value for CSS; custom/dark resolve correctly.
export function dataTheme(state: ThemeState): ThemeName {
  return state.name;
}

// Apply to a DOM root (documentElement). No-op if no DOM.
export function applyTheme(state: ThemeState, root?: HTMLElement): void {
  const el = root ?? (typeof document !== "undefined" ? document.documentElement : undefined);
  if (!el) return;
  el.setAttribute("data-theme", dataTheme(state));
  el.classList.toggle("transparent", state.transparencyPct > 0);
  const props = customProperties(state);
  // clear previously set tokens first
  for (const v of Object.values(TOKEN_VAR)) el.style.removeProperty(v);
  for (const v of ["--app-transparency", "--app-alpha", "--app-blur", "--app-blur-pct"]) el.style.removeProperty(v);
  for (const [k, v] of Object.entries(props)) el.style.setProperty(k, v);
}

const STORAGE_KEY = "luna.theme";

export function loadTheme(storage?: Storage): ThemeState {
  try {
    const s = storage ?? (typeof localStorage !== "undefined" ? localStorage : undefined);
    const raw = s?.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_THEME };
    return validateTheme(JSON.parse(raw));
  } catch {
    return { ...DEFAULT_THEME }; // corrupt -> luna
  }
}

export function saveTheme(state: ThemeState, storage?: Storage): void {
  try {
    const s = storage ?? (typeof localStorage !== "undefined" ? localStorage : undefined);
    s?.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch { /* storage unavailable; in-memory still applies */ }
}
