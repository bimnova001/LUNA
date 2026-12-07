import assert from "node:assert/strict";
import test from "node:test";
import { filterWallpapers } from "./wallpaperSearch.ts";

const videos = [
  { id: 1, title: "Sunset Beach", path: String.raw`D:\Videos\sunset.mp4`, video: { speed: 1.5 } },
  { id: 2, title: "ทะเลเช้า", path: String.raw`D:\Clips\thai.mkv`, video: { muted: false } },
  { id: 3, title: "City", path: String.raw`D:\Videos\Night Skyline.webm`, video: { brightness: 10 } },
];

test("empty query returns all in original order", () => {
  assert.deepEqual(filterWallpapers(videos, ""), videos);
  assert.deepEqual(filterWallpapers(videos, "   "), videos);
  assert.notEqual(filterWallpapers(videos, ""), videos);
});

test("search matches title or path case-insensitively", () => {
  assert.deepEqual(filterWallpapers(videos, "sunset").map((v) => v.id), [1]);
  assert.deepEqual(filterWallpapers(videos, "SUNSET").map((v) => v.id), [1]);
  assert.deepEqual(filterWallpapers(videos, "night skyline").map((v) => v.id), [3]);
  assert.deepEqual(filterWallpapers(videos, String.raw`d:\clips`.toUpperCase()).map((v) => v.id), [2]);
});

test("search matches Unicode Thai titles + no match + per-video fields untouched", () => {
  const match = filterWallpapers(videos, "ทะเล");
  assert.deepEqual(match.map((v) => v.id), [2]);
  assert.equal(match[0].video?.muted, false);
  assert.deepEqual(filterWallpapers(videos, "not found"), []);
});
