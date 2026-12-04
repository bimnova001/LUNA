import { writable } from "svelte/store";

// @ts-expect-error Tauri provides invoke at runtime inside gui.exe
import { invoke } from "@tauri-apps/api/core";
// @ts-expect-error Tauri provides listen at runtime inside gui.exe
import { listen } from "@tauri-apps/api/event";

export type AgentState = {
  settings: Record<string, unknown>;
  library: Array<Record<string, unknown>>;
  assignments: Array<Record<string, unknown>>;
  spanning: { wallpaper: string | null };
  renderers: Array<Record<string, unknown>>;
  monitors: Array<Record<string, unknown>>;
  paused: boolean;
};

export const agentState = writable<AgentState | null>(null);
export const connected = writable(false);

export async function request(req: unknown): Promise<unknown> {
  try {
    return await invoke("agent_request", { request: req });
  } catch (e) {
    return { Error: { detail: String(e) } };
  }
}

export function stateChangedFrom(ev: unknown): AgentState | null {
  if (!ev || typeof ev !== "object") return null;
  const sc = (ev as Record<string, unknown>)["StateChanged"];
  return sc ? (sc as AgentState) : null;
}

export async function refresh(): Promise<void> {
  const ev = await request("GetState");
  const s = stateChangedFrom(ev);
  if (s) agentState.set(s);
}

export async function startPush(): Promise<void> {
  await refresh();
  // protocol-3 pushed events (dedicated subscription in gui.exe Rust)
  for (const name of [
    "agent://state-changed",
    "agent://monitor-changed",
    "agent://renderer-crashed",
    "agent://metrics",
  ]) {
    await listen(name, async () => {
      if (name === "agent://state-changed") {
        // event payload also carries state; simplest robust: refetch
      }
      await refresh();
    });
  }
  await listen("agent://connected", () => { connected.set(true); refresh(); });
  await listen("agent://disconnected", () => { connected.set(false); });
}

