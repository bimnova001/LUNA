<script lang="ts">
  import { onMount } from "svelte";
  import logoUrl from "./logo.svg";
  import { t, type Lang } from "./i18n";
  import { agentState, connected, startPush, request, refresh, lastError } from "./store";
  // @ts-expect-error Tauri provides convertFileSrc at runtime inside gui.exe
  import { convertFileSrc } from "@tauri-apps/api/core";

  type Tab = "wallpapers" | "monitors" | "settings" | "status" | "logs";
  let tab = $state<Tab>("wallpapers");

  let lang = $derived<Lang>(
    ($agentState?.settings?.language as Lang) === "en" ? "en" : "th",
  );

  let library = $derived($agentState?.library ?? []);
  let monitors = $derived($agentState?.monitors ?? []);
  let renderers = $derived($agentState?.renderers ?? []);
  let assignments = $derived($agentState?.assignments ?? []);
  let spanningWallpaper = $derived($agentState?.spanning?.wallpaper ?? null);
  let spanning = $derived(!!($agentState?.settings as any)?.spanning);
  let paused = $derived(!!$agentState?.paused);
  let logs = $state<string[]>([]);
  let metrics = $state<any[]>([]);
  let pickMonitor = $state<string>("");
  let pickSpan = $state<string>("");

  function monKey(m: any) { return m?.key; }
  function monName(m: any) { return m?.key?.device_name ?? "?"; }
  function labelOf(m: any) { return m?.key?.device_name ?? "?"; }

  function assignedFor(m: any): string | null {
    const key = monKey(m);
    const a = assignments.find((x: any) => JSON.stringify(x.monitor) === JSON.stringify(key));
    return (a?.wallpaper as string) ?? null;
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

  // Reset: full `Settings::default()`; agent `SetSettings` merge applies every field.
  const DEFAULT_SETTINGS = {
    start_with_windows: false,
    language: "th",
    fps_cap: "Fps30",
    pause_on_battery: true,
    pause_on_fullscreen: true,
    pause_on_lock: true,
    keep_agent_alive: true,
    spanning: false,
    fit: "cover",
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
  function thumbSrc(w: any): string {
    const p = w?.thumb;
    if (!p || typeof p !== "string") return "";
    try { return convertFileSrc(p); } catch { return ""; }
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

  onMount(() => { startPush(); });
</script>

<main>
  <header>
    <img src={logoUrl} alt="LUNA" class="logo" width="28" height="28" />
    <h1>{t(lang, "app.name")}</h1>
    {#if !$connected}<span class="badge warn">{t(lang, "status.disconnected")}</span>{/if}
    {#if paused}<span class="badge">{t(lang, "status.paused")}</span>{/if}
  </header>
  {#if $lastError}
    <p class="badge warn errors" role="alert">{t(lang, "errors.request")}: {t(lang, $lastError) === $lastError ? $lastError : t(lang, $lastError)}</p>
  {/if}

  <nav>
    {#each [
      ["wallpapers", "nav.wallpapers"],
      ["monitors", "nav.monitors"],
      ["settings", "nav.settings"],
      ["status", "nav.status"],
      ["logs", "nav.logs"],
    ] as [k, label]}
      <button class:active={tab === k} onclick={() => (tab = k as Tab)}>{t(lang, label)}</button>
    {/each}
  </nav>

  <section>
    {#if tab === "wallpapers"}
      <div class="row">
        <button onclick={importVideos}>{t(lang, "wallpapers.import")}</button>
        <label>{t(lang, "wallpapers.pick_monitor")}
          <select bind:value={pickMonitor}>
            {#each monitors as m}<option value={labelOf(m)}>{monName(m)}</option>{/each}
          </select>
        </label>
      </div>
      {#if library.length === 0}<p>{t(lang, "wallpapers.empty")}</p>{/if}
      <ul class="grid">
        {#each library as w}
          <li>
            {#if thumbSrc(w)}
              <img class="thumb" src={thumbSrc(w)} alt={t(lang, "wallpapers.thumb")} width="64" height="36" />
            {/if}
            <strong>{(w as any).title ?? "?"}</strong>
            {#if (w as any).blacklisted}<span class="badge warn">{t(lang, "wallpapers.blacklisted")}</span>{/if}
            {#if (w as any).missing}<span class="badge warn">{t(lang, "wallpapers.missing")}</span>{/if}
            <div class="small">{(w as any).path}</div>
            <div class="small">
              {t(lang, "wallpapers.duration")}: {fmtDuration((w as any).duration_ms)} ·
              {t(lang, "wallpapers.crash_count")}: {(w as any).crash_count ?? 0}
            </div>
            <div class="row">
              <button onclick={() => assign(monitors.find((m: any) => labelOf(m) === pickMonitor) ?? monitors[0], (w as any).id)}>
                {t(lang, "wallpapers.assign")}
              </button>
              <button onclick={() => removeWallpaper((w as any).id)}>{t(lang, "wallpapers.remove")}</button>
              {#if (w as any).blacklisted || (w as any).missing}
                <button onclick={() => recover((w as any).id)}>{t(lang, "status.recover")}</button>
              {/if}
            </div>
          </li>
        {/each}
      </ul>

    {:else if tab === "monitors"}
      <label class="row">
        <input type="checkbox" checked={spanning} onchange={(e) => setSetting("spanning", (e.target as HTMLInputElement).checked)} />
        {t(lang, "monitors.spanning")}
      </label>
      {#if spanning}
        <label>{t(lang, "monitors.spanning_pick")}
          <select value={spanningWallpaper ?? ""} onchange={(e) => setSpanningPick((e.target as HTMLSelectElement).value || null)}>
            <option value="">{t(lang, "monitors.none_pick")}</option>
            {#each library as w}<option value={(w as any).id}>{(w as any).title}</option>{/each}
          </select>
        </label>
      {/if}
      <ul>
        {#each monitors as m}
          <li>
            <strong>{monName(m)}</strong>
            {t(lang, "monitors.geometry")}: {(m as any).w},{(m as any).h} @{(m as any).x},{(m as any).y} {t(lang, "monitors.dpi")}={(m as any).dpi}
            {t(lang, "monitors.key")}: <span class="small">{JSON.stringify(monKey(m))}</span>
            {#if !spanning}
              <select value={assignedFor(m) ?? ""} onchange={(e) => assign(m, (e.target as HTMLSelectElement).value || null)}>
                <option value="">{t(lang, "monitors.none_pick")}</option>
                {#each library as w}<option value={(w as any).id}>{(w as any).title}</option>{/each}
              </select>
            {/if}
          </li>
        {/each}
      </ul>

    {:else if tab === "settings"}
      <div class="form">
        <label>{t(lang, "settings.language")}
          <select value={lang} onchange={(e) => setLanguage((e.target as HTMLSelectElement).value as Lang)}>
            <option value="th">{t(lang, "settings.lang_th")}</option><option value="en">{t(lang, "settings.lang_en")}</option>
          </select>
        </label>
        <label>{t(lang, "settings.fps")}
          <select value={($agentState?.settings as any)?.fps_cap ?? "Fps30"} onchange={(e) => setSetting("fps_cap", (e.target as HTMLSelectElement).value)}>
            <option value="Fps30">{t(lang, "settings.fps30")}</option><option value="Fps60">{t(lang, "settings.fps60")}</option><option value="Source">{t(lang, "settings.fps_source")}</option>
          </select>
        </label>
        <label>{t(lang, "settings.fit")}
          <select value={($agentState?.settings as any)?.fit ?? "cover"} onchange={(e) => setSetting("fit", (e.target as HTMLSelectElement).value)}>
            <option value="cover">{t(lang, "settings.fit_cover")}</option><option value="contain">{t(lang, "settings.fit_contain")}</option>
            <option value="stretch">{t(lang, "settings.fit_stretch")}</option><option value="original">{t(lang, "settings.fit_original")}</option>
          </select>
        </label>
        {#each [
          ["pause_on_battery", "settings.pause_battery"],
          ["pause_on_fullscreen", "settings.pause_fullscreen"],
          ["pause_on_lock", "settings.pause_lock"],
          ["start_with_windows", "settings.start_with_windows"],
          ["keep_agent_alive", "settings.keep_agent_alive"],
          ["spanning", "settings.spanning"],
        ] as [k, label]}
          <label class="row">
            <input type="checkbox" checked={!!(($agentState?.settings as any)?.[k])} onchange={(e) => setSetting(k, (e.target as HTMLInputElement).checked)} />
            {t(lang, label)}
          </label>
        {/each}
        <button onclick={resetSettings}>{t(lang, "settings.reset")}</button>
      </div>

    {:else if tab === "status"}
      <div class="row">
        <button onclick={() => pauseResume(!paused)}>{paused ? t(lang, "status.resume") : t(lang, "status.pause")}</button>
        <button onclick={loadMetrics}>{t(lang, "logs.refresh")}</button>
      </div>
      {#if metrics.length}
        <h3>{t(lang, "status.running")} / {t(lang, "status.metrics")}</h3>
        <ul>
          {#each metrics as m}
            <li>
              {t(lang, "status.monitor")}={(m as any).monitor} —
              {t(lang, "status.fps")}={((m as any).snapshot?.fps ?? 0).toFixed(1)}
              {t(lang, "status.rss")}={Math.round(((m as any).snapshot?.rss_bytes ?? 0) / 1048576)}MB
              {t(lang, "status.vram")}={Math.round(((m as any).snapshot?.vram_bytes ?? 0) / 1048576)}MB
              {t(lang, "status.uptime")}={((m as any).snapshot?.uptime_secs ?? 0)}s
            </li>
          {/each}
        </ul>
      {/if}
      <ul>
        {#each renderers as r}
          <li>
            {t(lang, "status.monitor")}={(r as any).monitor} — {t(lang, "status.state")}={(r as any).state}
            {t(lang, "status.pid")}={(r as any).pid ?? t(lang, "status.none")} {t(lang, "status.attempt")}={(r as any).attempt}
            {#if (r as any).blacklisted}<span class="badge warn">{t(lang, "status.blacklisted")}</span>{/if}
            {#if (r as any).state === "GaveUp" || (r as any).state === "Stopped" || (r as any).blacklisted}
              <button onclick={() => recoverWallpaperFor((r as any).monitor)}>{t(lang, "status.recover")}</button>
            {/if}
          </li>
        {/each}
      </ul>

    {:else if tab === "logs"}
      <button onclick={loadLogs}>{t(lang, "logs.refresh")}</button>
      <pre class="logs">{logs.join("\n")}</pre>
    {/if}
  </section>
</main>

<style>
  :global(body) { margin: 0; font-family: system-ui, "Segoe UI", sans-serif; color: #0b1020; background: #f7f5ef; }
  main { padding: 12px; }
  header { display: flex; align-items: center; gap: 10px; }
  h1 { font-size: 18px; margin: 0; }
  nav { display: flex; gap: 6px; margin: 10px 0; flex-wrap: wrap; }
  button.active { background: #1a2247; color: #f6e9c8; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin: 6px 0; }
  .grid { list-style: none; padding: 0; display: grid; gap: 8px; }
  .grid li { border: 1px solid #ddd; border-radius: 8px; padding: 8px; background: #fff; }
  .small { font-size: 11px; opacity: .6; word-break: break-all; }
  .badge { font-size: 11px; padding: 1px 6px; border-radius: 6px; background: #e5e0d2; }
  .badge.warn { background: #f3c9c4; }
  .thumb { border-radius: 4px; object-fit: cover; margin-right: 6px; vertical-align: middle; }
  .errors { display: block; margin: 6px 0; }
  .logo { border-radius: 6px; }
  .form { display: grid; gap: 8px; }
  .logs { white-space: pre-wrap; font-size: 11px; max-height: 50vh; overflow: auto; background: #fff; padding: 8px; border-radius: 8px; }
</style>









