import assert from "node:assert/strict";
import test from "node:test";
import { VIDEO_DEFAULTS, clampColor, clampSpeed, sanitizedVideo } from "./wallpaperSettings.ts";

test("video defaults are muted neutral 1x", () => {
  assert.deepEqual(VIDEO_DEFAULTS, {
    muted: true,
    brightness: 0,
    contrast: 0,
    saturation: 0,
    hue: 0,
    gamma: 0,
    speed: 1.0,
  });
});

test("color clamps rounds invalid to safe range", () => {
  assert.equal(clampColor(-999), -100);
  assert.equal(clampColor(999), 100);
  assert.equal(clampColor(12.6), 13);
  assert.equal(clampColor(NaN), 0);
  assert.equal(clampColor(Infinity), 0);
  assert.equal(clampColor("12"), 0);
});

test("speed clamps invalid to safe range", () => {
  assert.equal(clampSpeed(0.01), 0.25);
  assert.equal(clampSpeed(99), 4);
  assert.equal(clampSpeed(1.5), 1.5);
  assert.equal(clampSpeed(NaN), 1);
  assert.equal(clampSpeed(Infinity), 1);
  assert.equal(clampSpeed("1.5"), 1);
});

test("sanitizedVideo merges partial + clamps + legacy missing fields", () => {
  assert.deepEqual(sanitizedVideo(undefined), VIDEO_DEFAULTS);
  assert.deepEqual(sanitizedVideo({}), VIDEO_DEFAULTS);
  assert.equal(sanitizedVideo({ muted: false }).muted, false);
  assert.equal(sanitizedVideo({ muted: true }).muted, true);
  assert.equal(sanitizedVideo({ muted: "false" as any }).muted, true);
  assert.equal(sanitizedVideo({ muted: 0 as any }).muted, true);
  assert.equal(sanitizedVideo({ muted: null as any }).muted, true);
  assert.deepEqual(sanitizedVideo({ muted: false, brightness: 150, speed: 9 }), {
    ...VIDEO_DEFAULTS,
    muted: false,
    brightness: 100,
    speed: 4,
  });
});
