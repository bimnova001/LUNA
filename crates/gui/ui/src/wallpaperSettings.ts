export type VideoSettings = {
  muted: boolean;
  brightness: number;
  contrast: number;
  saturation: number;
  hue: number;
  gamma: number;
  speed: number;
};

export const VIDEO_MIN_COLOR = -100;
export const VIDEO_MAX_COLOR = 100;
export const VIDEO_MIN_SPEED = 0.25;
export const VIDEO_MAX_SPEED = 4.0;

export const VIDEO_DEFAULTS: VideoSettings = {
  muted: true,
  brightness: 0,
  contrast: 0,
  saturation: 0,
  hue: 0,
  gamma: 0,
  speed: 1.0,
};

export function clampColor(value: unknown): number {
  const n = typeof value === "number" && Number.isFinite(value) ? value : 0;
  return Math.max(VIDEO_MIN_COLOR, Math.min(VIDEO_MAX_COLOR, Math.round(n)));
}

export function clampSpeed(value: unknown): number {
  const n = typeof value === "number" && Number.isFinite(value) ? value : 1.0;
  return Math.max(VIDEO_MIN_SPEED, Math.min(VIDEO_MAX_SPEED, n));
}

export function sanitizedVideo(value: Partial<VideoSettings> | null | undefined): VideoSettings {
  return {
    muted: typeof value?.muted === "boolean" ? value.muted : VIDEO_DEFAULTS.muted,
    brightness: clampColor(value?.brightness ?? 0),
    contrast: clampColor(value?.contrast ?? 0),
    saturation: clampColor(value?.saturation ?? 0),
    hue: clampColor(value?.hue ?? 0),
    gamma: clampColor(value?.gamma ?? 0),
    speed: clampSpeed(value?.speed ?? 1.0),
  };
}
