<script lang="ts">
  import { onMount } from "svelte";
  import logoUrl from "./logo.svg";

  let title = $state("LUNA");
  let tab = $state<"wallpapers" | "monitors" | "settings" | "status" | "logs">("wallpapers");

  onMount(() => {});
</script>

<main>
  <header>
    <img src={logoUrl} alt="LUNA" class="logo" width="28" height="28" />
    <h1>{title}</h1>
  </header>
  <nav>
    <button class:active={tab === "wallpapers"} onclick={() => (tab = "wallpapers")}>Wallpapers</button>
    <button class:active={tab === "monitors"} onclick={() => (tab = "monitors")}>Monitors</button>
    <button class:active={tab === "settings"} onclick={() => (tab = "settings")}>Settings</button>
    <button class:active={tab === "status"} onclick={() => (tab = "status")}>Status</button>
    <button class:active={tab === "logs"} onclick={() => (tab = "logs")}>Logs</button>
  </nav>
  <section>
    {#if tab === "wallpapers"}<p>Wallpapers</p>{/if}
    {#if tab === "monitors"}<p>Monitors</p>{/if}
    {#if tab === "settings"}<p>Settings</p>{/if}
    {#if tab === "status"}<p>Status</p>{/if}
    {#if tab === "logs"}<p>Logs</p>{/if}
  </section>
</main>

<style>
  :global(body) { margin: 0; font-family: system-ui, "Segoe UI", sans-serif; }
  main { padding: 12px; color: #0b1020; }
  header { display: flex; align-items: center; gap: 10px; }
  nav { display: flex; gap: 6px; margin: 10px 0; flex-wrap: wrap; }
  button.active { background: #1a2247; color: #f6e9c8; }
  .logo { border-radius: 6px; }
</style>
