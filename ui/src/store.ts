import { createSignal } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import { ipc } from "./ipc";
import type { ChromeState } from "./types";

const [state, setState] = createSignal<ChromeState | null>(null);
export { state };

let started = false;
/** One snapshot now, then every change the core reports. */
export async function connect() {
  if (started) return;
  started = true;
  await listen<ChromeState>("state://changed", (e) => setState(e.payload));
  setState(await ipc.state());
}
