import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_THEME, LUNA_LIGHT, LUNA_DARK, customProperties, validateTheme, validateCustom,
  isThemeName, loadTheme, saveTheme, clampPct, blurPx, appAlpha, MAX_BLUR_PX,
  type ThemeState,
} from "./theme.ts";

test("default is luna, no transparency, no blur", () => {
  assert.deepEqual(DEFAULT_THEME, { name: "luna", custom: {}, transparencyPct: 0, blurPct: 0 });
});

test("luna light tokens preserved when no custom", () => {
  const props = customProperties({ name: "luna", custom: {}, transparencyPct: 0, blurPct: 0 });
  assert.equal(props["--bg"], LUNA_LIGHT.bg);
  assert.equal(props["--accent"], "#1a2247");
  assert.equal(props["--ink"], "#0c0f1a");
});

test("dark built-in uses dark tokens", () => {
  const props = customProperties({ name: "dark", custom: {}, transparencyPct: 0, blurPct: 0 });
  assert.equal(props["--bg"], LUNA_DARK.bg);
  assert.equal(props["--accent"], LUNA_DARK.accent);
  assert.notEqual(props["--bg"], LUNA_LIGHT.bg);
});

test("custom overrides built-in", () => {
  const props = customProperties({ name: "luna", custom: { accent: "#ff0000", bg: "#000" }, transparencyPct: 0, blurPct: 0 });
  assert.equal(props["--accent"], "#ff0000");
  assert.equal(props["--bg"], "#000");
  assert.equal(props["--ink"], LUNA_LIGHT.ink);
});

test("transparency % + blur % map to CSS props; bg token kept", () => {
  const props = customProperties({ name: "dark", custom: {}, transparencyPct: 60, blurPct: 50 });
  assert.equal(props["--app-transparency"], "60%");
  assert.equal(props["--app-alpha"], "0.4");
  assert.equal(props["--app-blur"], `${Math.round(0.5 * MAX_BLUR_PX)}px`);
  assert.equal(props["--app-blur-pct"], "50%");
  assert.equal(props["--bg"], LUNA_DARK.bg); // not replaced; CSS applies alpha
  assert.equal(props["--accent"], LUNA_DARK.accent);
});

test("transparency/blur clamped 0..100; invalid -> 0", () => {
  assert.equal(clampPct(-5), 0);
  assert.equal(clampPct(150), 100);
  assert.equal(clampPct(NaN), 0);
  assert.equal(clampPct("50" as unknown), 50);
  assert.equal(clampPct("x"), 0);
  assert.equal(appAlpha(0), 1);
  assert.equal(appAlpha(100), 0);
  assert.equal(appAlpha(50), 0.5);
  assert.equal(blurPx(0), 0);
  assert.equal(blurPx(100), MAX_BLUR_PX);
  const p = customProperties({ name: "luna", custom: {}, transparencyPct: 999, blurPct: -5 });
  assert.equal(p["--app-transparency"], "100%");
  assert.equal(p["--app-blur"], "0px");
});

test("validateCustom drops junk + unknown keys + non-strings", () => {
  const c = validateCustom({ accent: "#123", evil: "x", ink: 5, bg: "", nope: {}, font: "x".repeat(500) });
  assert.deepEqual(c, { accent: "#123" });
  assert.deepEqual(validateCustom(null), {});
  assert.deepEqual(validateCustom("nope"), {});
  assert.deepEqual(validateCustom(42), {});
});

test("validateTheme: corrupt -> luna; bad name -> luna; pct clamped; legacy transparent:true -> 100", () => {
  assert.deepEqual(validateTheme(null), DEFAULT_THEME);
  assert.deepEqual(validateTheme("x"), DEFAULT_THEME);
  assert.deepEqual(validateTheme({ name: "nope", transparent: "yes" }), { name: "luna", custom: {}, transparencyPct: 0, blurPct: 0 });
  assert.equal(validateTheme({ name: "dark" }).name, "dark");
  // legacy boolean transparent
  assert.equal(validateTheme({ name: "dark", transparent: true }).transparencyPct, 100);
  // explicit pct
  const v = validateTheme({ name: "dark", transparencyPct: 33, blurPct: 77 });
  assert.equal(v.transparencyPct, 33);
  assert.equal(v.blurPct, 77);
  assert.equal(validateTheme({ transparencyPct: 250 }).transparencyPct, 100);
  assert.equal(validateTheme({ blurPct: -3 }).blurPct, 0);
});

test("isThemeName", () => {
  assert.ok(isThemeName("luna") && isThemeName("dark") && isThemeName("custom"));
  assert.ok(!isThemeName("x") && !isThemeName(1) && !isThemeName(null));
});

test("loadTheme corrupt storage -> default; roundtrip via storage", () => {
  const mem = new Map<string, string>();
  const storage = {
    getItem: (k: string) => mem.get(k) ?? null,
    setItem: (k: string, v: string) => { mem.set(k, v); },
    removeItem: (k: string) => { mem.delete(k); },
    clear: () => mem.clear(),
    key: () => null, length: 0,
  } as unknown as Storage;
  assert.deepEqual(loadTheme(storage), DEFAULT_THEME);
  mem.set("luna.theme", "{not json");
  assert.deepEqual(loadTheme(storage), DEFAULT_THEME);
  const s: ThemeState = { name: "custom", custom: { accent: "#abc" }, transparencyPct: 25, blurPct: 40 };
  saveTheme(s, storage);
  assert.deepEqual(loadTheme(storage), s);
});
