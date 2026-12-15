<script lang="ts">
  import { onMount } from "svelte";
  import logoUrl from "./logo.svg";
  import { t, type Lang } from "./i18n";
  import { applyTheme, loadTheme, saveTheme, type ThemeState, type ThemeName, type CustomTheme } from "./theme";
  import { sanitizedVideo, type VideoSettings } from "./wallpaperSettings";
  import { filterWallpapers } from "./wallpaperSearch";
  import { agentState, connected, startPush, request, refresh, lastError } from "./store";
  // @ts-expect-error Tauri provides convertFileSrc at runtime inside gui.exe
  import { convertFileSrc, invoke } from "@tauri-apps/api/core";

  type Tab = "wallpapers" | "monitors" | "settings" | "status" | "logs";
  let tab = $state<Tab>("wallpapers");

  let lang = $derived<Lang>(
    ($agentState?.settings?.language as Lang) === "en" ? "en" : "th",
  );

  let library = $derived($agentState?.library ?? []);
  let wallpaperQuery = $state<string>("");
  let shownLibrary = $derived(filterWallpapers(library as any[], wallpaperQuery));
  let monitors = $derived($agentState?.monitors ?? []);
  let renderers = $derived($agentState?.renderers ?? []);
  let gpus = $derived<any[]>(($agentState as any)?.gpus ?? []);
  let savedGpu = $derived<{ luid?: number; name?: string } | null>((($agentState?.settings as any)?.gpu ?? null));
  let savedGpuId = $derived<string>(savedGpuOf(savedGpu));
  // LUID survives identical adapter names (e.g. two of the same card).
  function gpuId(g: any): string { return `luid:${g?.luid ?? 0}`; }
  function savedGpuOf(g: { luid?: number; name?: string } | null): string {
    if (!g) return "";
    return g.luid ? `luid:${g.luid}` : g.name ? `name:${g.name}` : "";
  }
  function savedGpuInstalled(): boolean {
    return !!savedGpu && gpus.some((g: any) =>
      (savedGpu?.luid && g?.luid === savedGpu.luid) || (!!savedGpu?.name && g?.name === savedGpu.name));
  }
  let assignments = $derived($agentState?.assignments ?? []);
  let spanningWallpaper = $derived($agentState?.spanning?.wallpaper ?? null);
  let spanning = $derived(!!($agentState?.settings as any)?.spanning);
  let paused = $derived(!!$agentState?.paused);
  let logs = $state<string[]>([]);
  let metrics = $state<any[]>([]);
  let pickMonitor = $state<string>("");
  $effect(() => { if (!pickMonitor && monitors.length) pickMonitor = labelOf(monitors[0]); });
  let pickSpan = $state<string>("");

  const TABS: [Tab, string][] = [
    ["wallpapers", "nav.wallpapers"],
    ["monitors", "nav.monitors"],
    ["settings", "nav.settings"],
    ["status", "nav.status"],
    ["logs", "nav.logs"],
  ];

  function monKey(m: any) { return m?.key; }
  function monName(m: any) { return m?.key?.device_name ?? "?"; }
  function labelOf(m: any) { return m?.key?.device_name ?? "?"; }

  function assignedFor(m: any): string | null {
    const key = monKey(m);
    const a = assignments.find((x: any) => JSON.stringify(x.monitor) === JSON.stringify(key));
    return (a?.wallpaper as string) ?? null;
  }

  // live renderer status per monitor label (signature: status dot)
  function rendererFor(label: string): any | null {
    return renderers.find((r: any) => r.monitor === label) ?? null;
  }
  function rendererState(label: string): string {
    return rendererFor(label)?.state ?? "Stopped";
  }

  async function importVideos() {
    // Real file picker (Tauri dialog) + drag-drop via @tauri-apps/plugin-dialog.
    let paths: string[] = [];
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({
        multiple: true,
        title: t(lang, "wallpapers.import"),
        filters: [{ name: t(lang, "wallpapers.video"), extensions: ["mp4", "mkv", "webm", "mov", "m4v", "avi"] }],
      });
      if (Array.isArray(picked)) paths = picked as string[];
      else if (typeof picked === "string") paths = [picked];
    } catch (e) {
      // fall back to headless path list if dialog unavailable
      const raw = window.prompt(t(lang, "wallpapers.import") + " (" + t(lang, "wallpapers.pick_paths") + ")");
      paths = raw ? raw.split(",").map((s) => s.trim()).filter(Boolean) : [];
    }
    if (paths.length === 0) return;
    await request({ ImportVideos: { paths } });
    await refresh();
  }
  async function removeWallpaper(id: string) {
    await request({ RemoveWallpaper: { id } });
    await refresh();
  }
  async function assign(monitor: any, id: string | null) {
    await request({ Assign: { monitor: monKey(monitor), wallpaper: id } });
    await refresh();
  }
  function videoFor(wallpaper: any): VideoSettings {
    return sanitizedVideo((wallpaper as any)?.video ?? {});
  }
  async function updateWallpaperVideo(id: string, patch: Partial<VideoSettings>) {
    const wallpaper = library.find((w: any) => w.id === id) as any;
    const video = sanitizedVideo({ ...videoFor(wallpaper), ...patch });
    await request({ SetWallpaperVideo: { id, video } });
    await refresh();
  }
  async function resetWallpaperVideo(id: string) {
    await request({ SetWallpaperVideo: { id, video: sanitizedVideo(undefined) } });
    await refresh();
  }
  async function setSpanningPick(id: string | null) {
    await request({ SetSpanning: { wallpaper: id } });
    await refresh();
  }
  async function setSetting(k: string, v: unknown) {
    const s = { ...(($agentState?.settings as any) ?? {}), [k]: v };
    await request({ SetSettings: { settings: s } });
    await refresh();
  }
  async function setLanguage(l: Lang) { await setSetting("language", l); }

  function gpuLabel(g: any): string {
    const mb = Math.round(Number(g?.dedicated_vram_bytes ?? 0) / 1048576);
    const vram = mb > 0 ? ` · ${mb >= 1024 ? (mb / 1024).toFixed(1) + " GB" : mb + " MB"}` : "";
    return `${g?.name ?? "?"}${vram}`;
  }
  async function setGpu(id: string) {
    const gpu = gpus.find((g: any) => gpuId(g) === id)
      ?? gpus.find((g: any) => `name:${g?.name}` === id);
    await setSetting("gpu", gpu ? { luid: gpu.luid, name: gpu.name } : null);
  }
  async function openGraphicsSettings() {
    try { await invoke("open_graphics_settings"); }
    catch (e) { console.error("open_graphics_settings", e); }
  }

  // ---- GUI theme (approach A): CSS-var + data-theme + custom + transparent ----
  let theme = $state<ThemeState>(loadTheme());
  function applyAndSaveTheme() { applyTheme(theme); saveTheme(theme); }
  function setThemeName(n: ThemeName) { theme = { ...theme, name: n }; applyAndSaveTheme(); }
  function setTransparencyPct(v: number) { theme = { ...theme, transparencyPct: v }; applyAndSaveTheme(); }
  function setBlurPct(v: number) { theme = { ...theme, blurPct: v }; applyAndSaveTheme(); }
  function setCustomToken(k: keyof CustomTheme, v: string) { theme = { ...theme, name: "custom", custom: { ...theme.custom, [k]: v } }; applyAndSaveTheme(); }
  function resetTheme() { theme = { name: "luna", custom: {}, transparencyPct: 0, blurPct: 0 }; applyAndSaveTheme(); }

  // Reset: full `Settings::default()`; agent `SetSettings` merge applies every field.
  const DEFAULT_SETTINGS = {
    start_with_windows: false,
    language: "th",
    fps_cap: "Fps30",
    pause_on_battery: true,
    pause_on_fullscreen: true,
    pause_on_lock: true,
    pause_on_minimized: true,
    pause_on_screen_off: true,
    keep_agent_alive: true,
    spanning: false,
    fit: "cover",
    gpu: null,
    downscale_cache: true,
  };
  async function resetSettings() {
    await request({ SetSettings: { settings: DEFAULT_SETTINGS } });
    await refresh();
  }

  function fmtDuration(ms: unknown): string {
    if (typeof ms !== "number" || !isFinite(ms)) return t(lang, "status.none");
    const s = Math.round(ms / 1000);
    const m = Math.floor(s / 60);
    return `${m}:${String(s % 60).padStart(2, "0")}`;
  }
  async function thumbSrc(w: any): Promise<string> {
    const p = w?.thumb;
    if (!p || typeof p !== "string") return "";
    // Entry imported before ffmpeg was found: `thumb` is the video itself.
    // A non-image would render as a broken icon, so show the placeholder.
    if (!/\.(jpe?g|png|webp|bmp|gif)$/i.test(p)) return "";
    // Prefer reading the thumb ourselves (no asset-protocol dependency);
    // fall back to Tauri's asset protocol, then empty.
    try { return await invoke<string>("read_thumb", { path: p }); }
    catch {
      try { return convertFileSrc(p); } catch { return ""; }
    }
  }
  async function recoverWallpaperFor(monitorLabel: string) {
    // resolve which wallpaper that renderer is playing (incl. spanning)
    let id: string | null = null;
    if (spanning && (spanningWallpaper as string | null)) id = spanningWallpaper as string;
    if (!id) {
      const m = monitors.find((x: any) => labelOf(x) === monitorLabel);
      if (m) id = assignedFor(m);
    }
    if (id) await recover(id);
    await refresh();
  }
  async function recover(id: string) {
    await request({ Recover: { id } });
    await refresh();
  }
  async function pauseResume(p: boolean) {
    await request(p ? "Pause" : "Resume");
    await refresh();
  }
  async function loadMetrics() {
    const ev = await request("GetMetrics");
    const m = (ev as any)?.Metrics ?? (ev as any)?.metrics ?? [];
    metrics = Array.isArray(m) ? m : [];
  }
  async function loadLogs() {
    const ev = await request({ GetLogs: { tail_lines: 200 } });
    const logsEv = (ev as any)?.Logs ?? (ev as any)?.logs;
    logs = logsEv?.lines ?? [];
  }

  onMount(() => { startPush(); applyTheme(theme); });
</script>

<main class="app">
  <aside class="sidebar" aria-label={t(lang, "nav.wallpapers")}>
    <div class="brand">
      <img src={logoUrl} alt="LUNA" class="logo" width="24" height="24" />
      <span class="wordmark">{t(lang, "app.name")}</span>
    </div>

    <nav aria-label={t(lang, "nav.status")}>
      {#each TABS as [k, label]}
        <button class="nav-item" class:active={tab === k} aria-current={tab === k ? "page" : undefined}
          onclick={() => (tab = k as Tab)}>{t(lang, label)}</button>
      {/each}
    </nav>

    <div class="sidebar-foot">
      <span class="status-line" class:ok={$connected} class:bad={!$connected}>
        <span class="dot" aria-hidden="true"></span>
        {$connected ? t(lang, "status.connected") : t(lang, "status.disconnected")}
      </span>
      {#if paused}<span class="status-line muted"><span class="dot paused" aria-hidden="true"></span>{t(lang, "status.paused")}</span>{/if}
    </div>
  </aside>

  <section class="content" aria-live="polite">
    {#if $lastError}
      <p class="notice warn" role="alert">
        {t(lang, "errors.request")}: {t(lang, $lastError) === $lastError ? $lastError : t(lang, $lastError)}
      </p>
    {/if}

    {#if tab === "wallpapers"}
      <header class="page-head">
        <h1>{t(lang, "nav.wallpapers")}</h1>
        <button class="primary" onclick={importVideos}>{t(lang, "wallpapers.import")}</button>
      </header>

      <div class="toolbar">
        <label class="field inline">{t(lang, "wallpapers.pick_monitor")}
          <select bind:value={pickMonitor}>
            <option value="" disabled>เลือกจอ…</option>
            {#each monitors as m}<option value={labelOf(m)}>{monName(m)}</option>{/each}
          </select>
        </label>
      </div>

      {#if library.length === 0}
        <p class="empty">{t(lang, "wallpapers.empty")}</p>
      {:else}
        <div class="toolbar wallpaper-search">
          <label class="field inline">{t(lang, "wallpapers.search")}
            <input type="search" bind:value={wallpaperQuery} placeholder={t(lang, "wallpapers.search_placeholder")} />
          </label>
          {#if wallpaperQuery.trim()}<button onclick={() => (wallpaperQuery = "")}>{t(lang, "wallpapers.search_clear")}</button>{/if}
          <span class="small" aria-live="polite">{t(lang, "wallpapers.search_results")}: {shownLibrary.length} / {library.length}</span>
        </div>
        {#if shownLibrary.length === 0}
          <p class="empty">{t(lang, "wallpapers.search_no_match")}</p>
        {:else}
        <ul class="grid">
          {#each shownLibrary as w}
            {@const v = videoFor(w as any)}
            <li class="card">
              <div class="card-media">
                {#await thumbSrc(w) then src}
                  {#if src}<img class="thumb" src={src} alt={t(lang, "wallpapers.thumb")} />{:else}<span class="thumb placeholder" aria-hidden="true"></span>{/if}
                {/await}
                <span class="dot {rendererState(labelOf(monitors.find((m: any) => assignedFor(m) === (w as any).id) ?? {}))}" aria-hidden="true"></span>
              </div>
              <div class="card-body">
                <strong class="title">{(w as any).title ?? "?"}</strong>
                <div class="meta">
                  {#if (w as any).blacklisted}<span class="tag warn">{t(lang, "wallpapers.blacklisted")}</span>{/if}
                  {#if (w as any).missing}<span class="tag warn">{t(lang, "wallpapers.missing")}</span>{/if}
                </div>
                <div class="small path">{(w as any).path}</div>
                <div class="small nums">
                  {t(lang, "wallpapers.duration")} {fmtDuration((w as any).duration_ms)}
                  · {t(lang, "wallpapers.crash_count")} {(w as any).crash_count ?? 0}
                </div>
                <div class="actions">
                  <button disabled={monitors.length === 0} onclick={() => assign(monitors.find((m: any) => labelOf(m) === pickMonitor) ?? monitors[0], (w as any).id)}>
                    {t(lang, "wallpapers.assign")}
                  </button>
                  {#if (w as any).blacklisted || (w as any).missing}
                    <button onclick={() => recover((w as any).id)}>{t(lang, "status.recover")}</button>
                  {/if}
                  <button class="danger" onclick={() => removeWallpaper((w as any).id)}>{t(lang, "wallpapers.remove")}</button>
                </div>
                <details class="video-settings">
                  <summary>{t(lang, "wallpapers.video_settings")}</summary>
                  <label class="row check">
                    <input type="checkbox" checked={v.muted} onchange={(e) => updateWallpaperVideo((w as any).id, { muted: (e.target as HTMLInputElement).checked })} />
                    {t(lang, "wallpapers.video_muted")}
                  </label>
                  <label class="field">{t(lang, "wallpapers.video_brightness")} <output>{v.brightness}</output>
                    <input type="range" min="-100" max="100" step="1" value={v.brightness} onchange={(e) => updateWallpaperVideo((w as any).id, { brightness: Number((e.target as HTMLInputElement).value) })} />
                  </label>
                  <label class="field">{t(lang, "wallpapers.video_contrast")} <output>{v.contrast}</output>
                    <input type="range" min="-100" max="100" step="1" value={v.contrast} onchange={(e) => updateWallpaperVideo((w as any).id, { contrast: Number((e.target as HTMLInputElement).value) })} />
                  </label>
                  <label class="field">{t(lang, "wallpapers.video_saturation")} <output>{v.saturation}</output>
                    <input type="range" min="-100" max="100" step="1" value={v.saturation} onchange={(e) => updateWallpaperVideo((w as any).id, { saturation: Number((e.target as HTMLInputElement).value) })} />
                  </label>
                  <label class="field">{t(lang, "wallpapers.video_hue")} <output>{v.hue}</output>
                    <input type="range" min="-100" max="100" step="1" value={v.hue} onchange={(e) => updateWallpaperVideo((w as any).id, { hue: Number((e.target as HTMLInputElement).value) })} />
                  </label>
                  <label class="field">{t(lang, "wallpapers.video_gamma")} <output>{v.gamma}</output>
                    <input type="range" min="-100" max="100" step="1" value={v.gamma} onchange={(e) => updateWallpaperVideo((w as any).id, { gamma: Number((e.target as HTMLInputElement).value) })} />
                  </label>
                  <label class="field">{t(lang, "wallpapers.video_speed")} <output>{v.speed.toFixed(2)}x</output>
                    <input type="range" min="0.25" max="4" step="0.05" value={v.speed} onchange={(e) => updateWallpaperVideo((w as any).id, { speed: Number((e.target as HTMLInputElement).value) })} />
                  </label>
                  <button onclick={() => resetWallpaperVideo((w as any).id)}>{t(lang, "wallpapers.video_reset")}</button>
                </details>
              </div>
            </li>
          {/each}
        </ul>
        {/if}
      {/if}

    {:else if tab === "monitors"}
      <header class="page-head"><h1>{t(lang, "nav.monitors")}</h1></header>

      <label class="row check">
        <input type="checkbox" checked={spanning} onchange={(e) => setSetting("spanning", (e.target as HTMLInputElement).checked)} />
        {t(lang, "monitors.spanning")}
      </label>
      {#if spanning}
        <label class="field">{t(lang, "monitors.spanning_pick")}
          <select value={spanningWallpaper ?? ""} onchange={(e) => setSpanningPick((e.target as HTMLSelectElement).value || null)}>
            <option value="">{t(lang, "monitors.none_pick")}</option>
            {#each library as w}<option value={(w as any).id}>{(w as any).title}</option>{/each}
          </select>
        </label>
      {/if}

      <ul class="list">
        {#each monitors as m}
          <li class="monitor">
            <div class="monitor-head">
              <span class="dot {rendererState(labelOf(m))}" aria-hidden="true"></span>
              <strong>{monName(m)}</strong>
              <span class="small nums">{(m as any).w}×{(m as any).h} @{(m as any).x},{(m as any).y} · {t(lang, "monitors.dpi")} {(m as any).dpi}</span>
            </div>
            <div class="small path">{t(lang, "monitors.key")} {JSON.stringify(monKey(m))}</div>
            {#if !spanning}
              <label class="field">{t(lang, "wallpapers.assign")}
                <select value={assignedFor(m) ?? ""} onchange={(e) => assign(m, (e.target as HTMLSelectElement).value || null)}>
                  <option value="">{t(lang, "monitors.none_pick")}</option>
                  {#each library as w}<option value={(w as any).id}>{(w as any).title}</option>{/each}
                </select>
              </label>
            {/if}
          </li>
        {/each}
      </ul>

    {:else if tab === "settings"}
      <header class="page-head">
        <h1>{t(lang, "nav.settings")}</h1>
        <button onclick={resetSettings}>{t(lang, "settings.reset")}</button>
      </header>

      <div class="form">
        <label class="field">{t(lang, "settings.language")}
          <select value={lang} onchange={(e) => setLanguage((e.target as HTMLSelectElement).value as Lang)}>
            <option value="th">{t(lang, "settings.lang_th")}</option><option value="en">{t(lang, "settings.lang_en")}</option>
          </select>
        </label>
        <label class="field">{t(lang, "settings.fps")}
          <select value={($agentState?.settings as any)?.fps_cap ?? "Fps30"} onchange={(e) => setSetting("fps_cap", (e.target as HTMLSelectElement).value)}>
            <option value="Fps30">{t(lang, "settings.fps30")}</option><option value="Fps60">{t(lang, "settings.fps60")}</option><option value="Source">{t(lang, "settings.fps_source")}</option>
          </select>
        </label>
        <label class="field">{t(lang, "settings.fit")}
          <select value={($agentState?.settings as any)?.fit ?? "cover"} onchange={(e) => setSetting("fit", (e.target as HTMLSelectElement).value)}>
            <option value="cover">{t(lang, "settings.fit_cover")}</option><option value="contain">{t(lang, "settings.fit_contain")}</option>
            <option value="stretch">{t(lang, "settings.fit_stretch")}</option><option value="original">{t(lang, "settings.fit_original")}</option>
          </select>
        </label>
        <p class="small">{t(lang, "settings.fit_hint")}</p>
        <label class="field">{t(lang, "settings.gpu")}
          <select value={savedGpuId} onchange={(e) => setGpu((e.target as HTMLSelectElement).value)}>
            <option value="">{t(lang, "settings.gpu_auto")}</option>
            {#each gpus as g}<option value={gpuId(g)}>{gpuLabel(g)}</option>{/each}
            {#if savedGpu && !savedGpuInstalled()}
              <option value={savedGpuOf(savedGpu)} disabled>
                {savedGpu.name ?? savedGpu.luid} ({t(lang, "settings.gpu_missing")})
              </option>
            {/if}
          </select>
        </label>
        <p class="small">{t(lang, "settings.gpu_hint")}</p>
        <button onclick={openGraphicsSettings}>{t(lang, "settings.open_graphics")}</button>

        <fieldset class="checks theme">
          <legend>{t(lang, "settings.theme")}</legend>
          <label class="field">{t(lang, "settings.theme")}
            <select value={theme.name} onchange={(e) => setThemeName((e.target as HTMLSelectElement).value as ThemeName)}>
              <option value="luna">{t(lang, "settings.theme_luna")}</option>
              <option value="dark">{t(lang, "settings.theme_dark")}</option>
              <option value="custom">{t(lang, "settings.theme_custom")}</option>
            </select>
          </label>
          <label class="field">{t(lang, "settings.theme_transparency")} <span class="pct">{theme.transparencyPct}%</span>
            <input type="range" min="0" max="100" step="1" value={theme.transparencyPct} oninput={(e) => setTransparencyPct(Number((e.target as HTMLInputElement).value))} />
          </label>
          <label class="field">{t(lang, "settings.theme_blur")} <span class="pct">{theme.blurPct}%</span>
            <input type="range" min="0" max="100" step="1" value={theme.blurPct} oninput={(e) => setBlurPct(Number((e.target as HTMLInputElement).value))} />
          </label>
          {#if theme.name === "custom"}
            <label class="field">{t(lang, "settings.theme_accent")}<input type="color" value={theme.custom.accent ?? "#1a2247"} onchange={(e) => setCustomToken("accent", (e.target as HTMLInputElement).value)} /></label>
            <label class="field">{t(lang, "settings.theme_bg")}<input type="color" value={theme.custom.bg ?? "#f4f3ef"} onchange={(e) => setCustomToken("bg", (e.target as HTMLInputElement).value)} /></label>
            <label class="field">{t(lang, "settings.theme_surface")}<input type="color" value={theme.custom.surface ?? "#ffffff"} onchange={(e) => setCustomToken("surface", (e.target as HTMLInputElement).value)} /></label>
            <label class="field">{t(lang, "settings.theme_ink")}<input type="color" value={theme.custom.ink ?? "#0c0f1a"} onchange={(e) => setCustomToken("ink", (e.target as HTMLInputElement).value)} /></label>
          {/if}
          <button type="button" onclick={resetTheme}>{t(lang, "settings.theme_reset")}</button>
        </fieldset>

        <fieldset class="checks">
          {#each [
            ["pause_on_battery", "settings.pause_battery"],
            ["pause_on_fullscreen", "settings.pause_fullscreen"],
            ["pause_on_lock", "settings.pause_lock"],
            ["pause_on_minimized", "settings.pause_minimized"],
            ["pause_on_screen_off", "settings.pause_screen_off"],
            ["start_with_windows", "settings.start_with_windows"],
            ["keep_agent_alive", "settings.keep_agent_alive"],
            ["spanning", "settings.spanning"],
            ["downscale_cache", "settings.downscale_cache"],
          ] as [k, label]}
            <label class="row check">
              <input type="checkbox" checked={!!(($agentState?.settings as any)?.[k])} onchange={(e) => setSetting(k, (e.target as HTMLInputElement).checked)} />
              {t(lang, label)}
            </label>
          {/each}
        </fieldset>
        <p class="small">{t(lang, "settings.downscale_cache_hint")}</p>
      </div>

    {:else if tab === "status"}
      <header class="page-head"><h1>{t(lang, "nav.status")}</h1></header>

      <div class="actions">
        <button class="primary" onclick={() => pauseResume(!paused)}>{paused ? t(lang, "status.resume") : t(lang, "status.pause")}</button>
        <button onclick={loadMetrics}>{t(lang, "logs.refresh")}</button>
      </div>

      {#if metrics.length}
        <h2>{t(lang, "status.running")} · {t(lang, "status.metrics")}</h2>
        <ul class="list">
          {#each metrics as m}
            <li class="nums">
              <span class="dot Running" aria-hidden="true"></span>
              {t(lang, "status.monitor")} {(m as any).monitor}
              · {t(lang, "status.fps")} {((m as any).snapshot?.fps ?? 0).toFixed(1)}
              · {t(lang, "status.rss")} {Math.round(((m as any).snapshot?.rss_bytes ?? 0) / 1048576)}MB
              · {t(lang, "status.vram")} {Math.round(((m as any).snapshot?.vram_bytes ?? 0) / 1048576)}MB
              · {t(lang, "status.uptime")} {((m as any).snapshot?.uptime_secs ?? 0)}s
            </li>
          {/each}
        </ul>
      {/if}

      <ul class="list">
        {#each renderers as r}
          <li>
            <span class="dot {(r as any).state}" aria-hidden="true"></span>
            {t(lang, "status.monitor")} {(r as any).monitor} · {t(lang, "status.state")} {(r as any).state}
            · {t(lang, "status.pid")} {(r as any).pid ?? t(lang, "status.none")} · {t(lang, "status.attempt")} {(r as any).attempt}
            {#if (r as any).blacklisted}<span class="tag warn">{t(lang, "status.blacklisted")}</span>{/if}
            {#if (r as any).state === "GaveUp" || (r as any).state === "Stopped" || (r as any).blacklisted}
              <button onclick={() => recoverWallpaperFor((r as any).monitor)}>{t(lang, "status.recover")}</button>
            {/if}
          </li>
        {/each}
      </ul>

    {:else if tab === "logs"}
      <header class="page-head">
        <h1>{t(lang, "nav.logs")}</h1>
        <button onclick={loadLogs}>{t(lang, "logs.refresh")}</button>
      </header>
      <pre class="logs">{logs.join("\n")}</pre>
    {/if}
  </section>
</main>

<style>
  /* LUNA design tokens — one tinted neutral ramp + one accent; 4px grid; quiet chrome */
  :global(:root) {
    --bg: #f4f3ef; --surface: #ffffff; --raised: #faf9f6;
    --ink: #0c0f1a; --ink-2: #4a4f5e; --muted: #6a7080;
    --line: rgba(12, 15, 26, 0.10);
    --accent: #1a2247; --accent-ink: #f6e9c8; --accent-soft: rgba(26, 34, 71, 0.10);
    --warn-bg: #f6e3df; --warn-ink: #8a2f23;
    --ok: #2e7d54; --bad: #b3261e; --paused: #b08a3e;
    --radius: 10px; --radius-sm: 7px;
    --font: system-ui, "Segoe UI", sans-serif;
  }
  :global(html, body) { height: 100%; }
  :global(body) { margin: 0; font-family: var(--font); color: var(--ink); background: var(--bg); font-size: 14px; line-height: 1.5; }
  /* transparency % + blur %: app + menu + body background alpha + backdrop blur (Tauri window transparent) */
  :global(:root.transparent), :global(:root.transparent body) { background: transparent; }
  :global(:root.transparent .app) {
    background: color-mix(in srgb, var(--bg), transparent var(--app-transparency, 0%));
    backdrop-filter: blur(var(--app-blur, 0px)); -webkit-backdrop-filter: blur(var(--app-blur, 0px));
  }
  /* menu/sidebar follows the SAME transparency + blur as main */
  :global(:root.transparent .app .sidebar) {
    background: color-mix(in srgb, var(--surface), transparent var(--app-transparency, 0%));
    backdrop-filter: blur(var(--app-blur, 0px)); -webkit-backdrop-filter: blur(var(--app-blur, 0px));
  }
  :global(*) { box-sizing: border-box; }
  :global(:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 4px; }
  @media (prefers-reduced-motion: reduce) { * { transition: none !important; animation: none !important; } }

  .app { display: grid; grid-template-columns: 240px 1fr; min-height: 100vh; background: var(--bg); }

  .sidebar {
    background: var(--surface); border-right: 1px solid var(--line);
    padding: 16px; display: flex; flex-direction: column; gap: 16px;
  }
  .brand { display: flex; align-items: center; gap: 8px; padding: 4px 4px 8px; }
  .logo { border-radius: 6px; }
  .wordmark { font-weight: 600; font-size: 15px; letter-spacing: 0.01em; }

  nav { display: flex; flex-direction: column; gap: 4px; }
  .nav-item {
    display: block; width: 100%; text-align: left; border: 0; background: transparent;
    color: var(--ink-2); padding: 8px 10px; border-radius: var(--radius-sm); font: inherit; cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }
  .nav-item:hover { background: var(--accent-soft); color: var(--ink); }
  .nav-item.active { background: var(--accent); color: var(--accent-ink); font-weight: 500; }

  .sidebar-foot { margin-top: auto; display: flex; flex-direction: column; gap: 8px; }
  .status-line { display: inline-flex; align-items: center; gap: 8px; color: var(--ink-2); font-size: 12px; }
  .status-line.muted { color: var(--muted); }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--muted); display: inline-block; flex: none; }
  .status-line.ok .dot { background: var(--ok); }
  .status-line.bad .dot { background: var(--bad); }
  .dot.Running { background: var(--ok); }
  .dot.Starting { background: var(--paused); }
  .dot.Stopped { background: var(--muted); }
  .dot.GaveUp { background: var(--bad); }
  .dot.paused { background: var(--paused); }

  .content { padding: 24px 28px; max-width: 1440px; }
  .page-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 16px; }
  h1 { font-size: 18px; font-weight: 600; margin: 0; }
  h2 { font-size: 14px; font-weight: 600; margin: 16px 0 8px; color: var(--ink-2); }

  .notice { padding: 10px 12px; border-radius: var(--radius-sm); margin: 0 0 16px; }
  .notice.warn { background: var(--warn-bg); color: var(--warn-ink); }
  .empty { color: var(--muted); padding: 24px 0; }

  button {
    font: inherit; border: 1px solid var(--line); background: var(--surface); color: var(--ink);
    padding: 7px 12px; border-radius: var(--radius-sm); cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease;
  }
  button:hover { background: var(--accent-soft); border-color: var(--accent); }
  button.primary { background: var(--accent); color: var(--accent-ink); border-color: var(--accent); font-weight: 500; }
  button.primary:hover { filter: brightness(1.06); }
  button.danger { color: var(--warn-ink); border-color: var(--warn-bg); }
  button.danger:hover { background: var(--warn-bg); border-color: var(--warn-ink); }

  .toolbar { margin-bottom: 16px; }
  .field { display: flex; flex-direction: column; gap: 6px; color: var(--ink-2); font-size: 13px; }
  .field.inline { flex-direction: row; align-items: center; gap: 8px; }
  select, input { font: inherit; color: var(--ink); background: var(--surface); border: 1px solid var(--line); border-radius: var(--radius-sm); padding: 7px 8px; }
  select { min-width: 140px; }

  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .check { color: var(--ink); font-size: 14px; padding: 6px 0; }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; margin: 8px 0; }

  .grid { list-style: none; margin: 0; padding: 0; display: grid; gap: 12px; grid-template-columns: repeat(auto-fill, minmax(248px, 1fr)); }
  .card { border: 1px solid var(--line); border-radius: var(--radius); background: var(--surface); overflow: hidden; display: flex; flex-direction: column; }
  .card-media { position: relative; aspect-ratio: 16 / 9; background: var(--raised); }
  .card-media .dot { position: absolute; top: 8px; right: 8px; box-shadow: 0 0 0 2px var(--surface); }
  .thumb { width: 100%; height: 100%; object-fit: cover; display: block; }
  .thumb.placeholder { width: 100%; height: 100%; background: var(--raised); }
  .card-body { padding: 12px; display: flex; flex-direction: column; gap: 6px; }
  .title { font-weight: 600; word-break: break-word; }
  .meta { display: flex; gap: 6px; flex-wrap: wrap; }
  .tag { font-size: 11px; padding: 2px 6px; border-radius: 999px; background: var(--accent-soft); color: var(--ink-2); }
  .tag.warn { background: var(--warn-bg); color: var(--warn-ink); }
  .small { font-size: 12px; color: var(--muted); }
  .path { word-break: break-all; }
  .nums { font-variant-numeric: tabular-nums; }
  .card .actions { margin-top: 4px; }
  .card .actions button { font-size: 12px; padding: 5px 9px; }
  .wallpaper-search { display: flex; flex-wrap: wrap; align-items: end; gap: 8px; }
  .wallpaper-search .field.inline { flex: 1 1 240px; }
  .wallpaper-search input[type="search"] { flex: 1; min-width: 140px; }
  .video-settings { margin-top: 6px; border-top: 1px solid var(--line); padding-top: 8px; }
  .video-settings summary { cursor: pointer; color: var(--ink); font-size: 13px; font-weight: 500; }
  .video-settings .field { margin: 9px 0; }
  .video-settings .check { margin: 6px 0; }
  .video-settings output { float: right; color: var(--muted); font-variant-numeric: tabular-nums; }
  .video-settings input[type="range"] { width: 100%; accent-color: var(--accent); padding: 0; border: 0; background: transparent; }
  .video-settings button { align-self: flex-start; font-size: 12px; padding: 5px 9px; }

  .list { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  .list li { border: 1px solid var(--line); border-radius: var(--radius); background: var(--surface); padding: 12px; display: flex; flex-direction: column; gap: 8px; }
  .monitor-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }

  .form { display: grid; gap: 14px; max-width: 520px; }
  .checks { border: 1px solid var(--line); border-radius: var(--radius); padding: 8px 12px; display: grid; gap: 4px; }
  fieldset { min-width: 0; }

  .logs { white-space: pre-wrap; font-size: 12px; max-height: 60vh; overflow: auto; background: var(--surface); border: 1px solid var(--line); padding: 12px; border-radius: var(--radius); font-family: ui-monospace, "Cascadia Code", Consolas, monospace; }

  @media (max-width: 760px) {
    .app { grid-template-columns: 1fr; }
    .sidebar { border-right: 0; border-bottom: 1px solid var(--line); }
    nav { flex-direction: row; flex-wrap: wrap; }
    .nav-item { width: auto; }
    .content { padding: 16px; }
  }
</style>
