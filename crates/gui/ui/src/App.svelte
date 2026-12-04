<script lang="ts">
  import { onMount } from "svelte";
  import logoUrl from "./logo.svg";
  import { t, type Lang } from "./i18n";
  import { agentState, connected, startPush, request, refresh } from "./store";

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
        filters: [{ name: "Video", extensions: ["mp4", "mkv", "webm", "mov", "m4v", "avi"] }],
      });
      if (Array.isArray(picked)) paths = picked as string[];
      else if (typeof picked === "string") paths = [picked];
    } catch (e) {
      // fall back to headless path list if dialog unavailable
      const raw = window.prompt(t(lang, "wallpapers.import") + " (paths, comma-separated)");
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
            <strong>{(w as any).title ?? "?"}</strong>
            {#if (w as any).blacklisted}<span class="badge warn">{t(lang, "wallpapers.blacklisted")}</span>{/if}
            {#if (w as any).missing}<span class="badge warn">{t(lang, "wallpapers.missing")}</span>{/if}
            <div class="small">{(w as any).path}</div>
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
            <option value="">—</option>
            {#each library as w}<option value={(w as any).id}>{(w as any).title}</option>{/each}
          </select>
        </label>
      {/if}
      <ul>
        {#each monitors as m}
          <li>
            <strong>{monName(m)}</strong> — {(m as any).w},{(m as any).h} @{(m as any).x},{(m as any).y} dpi={(m as any).dpi}
            {#if !spanning}
              <select value={assignedFor(m) ?? ""} onchange={(e) => assign(m, (e.target as HTMLSelectElement).value || null)}>
                <option value="">—</option>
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
            <option value="th">ไทย</option><option value="en">English</option>
          </select>
        </label>
        <label>{t(lang, "settings.fps")}
          <select value={($agentState?.settings as any)?.fps_cap ?? "Fps30"} onchange={(e) => setSetting("fps_cap", (e.target as HTMLSelectElement).value)}>
            <option value="Fps30">30</option><option value="Fps60">60</option><option value="Source">Source</option>
          </select>
        </label>
        <label>{t(lang, "settings.fit")}
          <select value={($agentState?.settings as any)?.fit ?? "cover"} onchange={(e) => setSetting("fit", (e.target as HTMLSelectElement).value)}>
            <option value="cover">cover</option><option value="contain">contain</option>
            <option value="stretch">stretch</option><option value="original">original</option>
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
      </div>

    {:else if tab === "status"}
      <div class="row">
        <button onclick={() => pauseResume(!paused)}>{paused ? t(lang, "status.resume") : t(lang, "status.pause")}</button>
        <button onclick={loadMetrics}>{t(lang, "logs.refresh")}</button>
      </div>
      {#if metrics.length}
        <h3>{t(lang, "status.running")} / metrics</h3>
        <ul>
          {#each metrics as m}
            <li>
              {(m as any).monitor} — fps={((m as any).snapshot?.fps ?? 0).toFixed(1)}
              RSS={Math.round(((m as any).snapshot?.rss_bytes ?? 0) / 1048576)}MB
              VRAM={Math.round(((m as any).snapshot?.vram_bytes ?? 0) / 1048576)}MB
              t={((m as any).snapshot?.uptime_secs ?? 0)}s
            </li>
          {/each}
        </ul>
      {/if}
      <ul>
        {#each renderers as r}
          <li>
            {(r as any).monitor} — {(r as any).state} pid={(r as any).pid ?? "-"} attempt={(r as any).attempt}
            {#if (r as any).blacklisted}<span class="badge warn">blacklisted</span>{/if}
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
  .logo { border-radius: 6px; }
  .form { display: grid; gap: 8px; }
  .logs { white-space: pre-wrap; font-size: 11px; max-height: 50vh; overflow: auto; background: #fff; padding: 8px; border-radius: 8px; }
</style>









