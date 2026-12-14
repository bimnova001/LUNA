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
  gpus: Array<Record<string, unknown>>;
  paused: boolean;
};

export const agentState = writable<AgentState | null>(null);
export const connected = writable(false);
export const lastError = writable<string | null>(null);

export async function request(req: unknown): Promise<unknown> {
  try {
    const ev = await invoke("agent_request", { request: req });
    // agent `Event::Error` is a typed reply, not a transport failure.
    const err = (ev as Record<string, { detail?: string } | undefined>)?.Error;
    if (err) lastError.set(err.detail ?? "errors.unknown");
    return ev;
  } catch (e) {
    // transport-level failure: agent not reachable
    lastError.set(String(e));
    connected.set(false);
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
  // A successful GetState proves the agent is reachable; reflect that.
  if (s) {
    agentState.set(s);
    connected.set(true);
    lastError.set(null);
  }
}

export async function startPush(): Promise<void> {
  try {
    // Register listeners BEFORE the first refresh so we never miss a
    // transient `agent://connected` event emitted by the Rust subscription.
    // protocol-3 pushed events (dedicated subscription in gui.exe Rust)
    for (const name of [
      "agent://state-changed",
      "agent://monitor-changed",
      "agent://renderer-crashed",
      "agent://metrics",
    ]) {
      await listen(name, async () => { await refresh(); });
    }
    await listen("agent://connected", () => { connected.set(true); lastError.set(null); refresh(); });
    await listen("agent://disconnected", () => { connected.set(false); });
    await listen("agent://error", (e) => {
      const p = e.payload as { detail?: string } | null;
      lastError.set(p?.detail ?? "errors.agent");
    });
  } catch (e) {
    // push unavailable; manual refresh still works
    connected.set(false);
  }
  // Pull once after listeners are in place; success sets connected=true.
  await refresh();
}
