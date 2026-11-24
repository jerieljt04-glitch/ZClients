import { listen } from "@tauri-apps/api/event";
import { onCleanup, onMount } from "solid-js";

/** Listen to a menu/core event for the life of a component. */
export function useEvent<T = unknown>(name: string, handler: (payload: T) => void) {
  onMount(async () => {
    const un = await listen<T>(name, (e) => handler(e.payload));
    onCleanup(un);
  });
}
