import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_THEME, LUNA_LIGHT, LUNA_DARK, customProperties, validateTheme, validateCustom,
  isThemeName, loadTheme, saveTheme, type ThemeState,
} from "./theme.ts";

test("default is luna, not transparent", () => {
  assert.deepEqual(DEFAULT_THEME, { name: "luna", custom: {}, transparent: false });
});

test("luna light tokens preserved when no custom", () => {
  const props = customProperties({ name: "luna", custom: {}, transparent: false });
  assert.equal(props["--bg"], LUNA_LIGHT.bg);
  assert.equal(props["--accent"], "#1a2247");
  assert.equal(props["--ink"], "#0c0f1a");
});

test("dark built-in uses dark tokens", () => {
  const props = customProperties({ name: "dark", custom: {}, transparent: false });
  assert.equal(props["--bg"], LUNA_DARK.bg);
  assert.equal(props["--accent"], LUNA_DARK.accent);
  assert.notEqual(props["--bg"], LUNA_LIGHT.bg);
});

test("custom overrides built-in", () => {
  const props = customProperties({ name: "luna", custom: { accent: "#ff0000", bg: "#000" }, transparent: false });
  assert.equal(props["--accent"], "#ff0000");
  assert.equal(props["--bg"], "#000");
  assert.equal(props["--ink"], LUNA_LIGHT.ink); // untouched
});

test("transparent makes app background transparent", () => {
  const props = customProperties({ name: "dark", custom: {}, transparent: true });
  assert.equal(props["--bg"], "transparent");
  assert.equal(props["--surface"], "transparent");
  assert.equal(props["--raised"], "transparent");
  assert.equal(props["--accent"], LUNA_DARK.accent); // accent unaffected
});

test("validateCustom drops junk + unknown keys + non-strings", () => {
  const c = validateCustom({ accent: "#123", evil: "x", ink: 5, bg: "", nope: {}, font: "x".repeat(500) });
  assert.deepEqual(c, { accent: "#123" });
  assert.deepEqual(validateCustom(null), {});
  assert.deepEqual(validateCustom("nope"), {});
  assert.deepEqual(validateCustom(42), {});
});

test("validateTheme: corrupt -> luna defaults; bad name -> luna; transparent only true", () => {
  assert.deepEqual(validateTheme(null), DEFAULT_THEME);
  assert.deepEqual(validateTheme("x"), DEFAULT_THEME);
  assert.deepEqual(validateTheme({ name: "nope", transparent: "yes" }), { name: "luna", custom: {}, transparent: false });
  assert.equal(validateTheme({ name: "dark", transparent: true }).name, "dark");
  assert.equal(validateTheme({ name: "dark", transparent: true }).transparent, true);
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
  // corrupt
  mem.set("luna.theme", "{not json");
  assert.deepEqual(loadTheme(storage), DEFAULT_THEME);
  // roundtrip
  const s: ThemeState = { name: "custom", custom: { accent: "#abc" }, transparent: true };
  saveTheme(s, storage);
  assert.deepEqual(loadTheme(storage), s);
});
