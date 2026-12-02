import { createStore, reconcile } from "solid-js/store";
import { listen } from "@tauri-apps/api/event";
import { ipc } from "./ipc";
import type { ChromeState } from "./types";

// The core re-sends the whole state many times a second while a page loads
// (progress, title). Each snapshot is merged into one store, matched by `id`,
// so profiles and tabs keep their identity: <For> rows stay in place and only
// the fields that changed update. (Replacing the object rebuilt every tab and
// sidebar row on each update: 160 tab rows for one 20-step load of 8 tabs.)
const [store, setStore] = createStore<{ s: ChromeState | null }>({ s: null });
const apply = (next: ChromeState) => setStore("s", reconcile(next, { key: "id" }));

/** The chrome state: null until the first snapshot arrives. */
export const state = () => store.s;

let started = false;
/** One snapshot now, then every change the core reports. */
export async function connect() {
  if (started) return;
  started = true;
  await listen<ChromeState>("state://changed", (e) => apply(e.payload));
  apply(await ipc.state());
}
