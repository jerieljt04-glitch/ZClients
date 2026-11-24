import { For, Show } from "solid-js";
import { state } from "./store";
import { ipc } from "./ipc";

const label = { mail: "Open in Email", search: "Open in Search" } as const;

// Plan section 8: a thin banner between the tabs and the page (the page moves
// down, nothing covers it). It hides itself after 8 s; VoiceOver reads it.
export function BlockedBanner() {
  return (
    <Show when={state()?.blocked}>
      {(b) => (
        <div role="alert" class="flex shrink-0 items-center gap-2 border-b border-amber-300/60 bg-amber-50 px-3 py-1.5 text-[12px] text-amber-950 dark:border-amber-500/30 dark:bg-amber-950/40 dark:text-amber-100">
          <span aria-hidden="true">⛔︎</span>
          <span class="min-w-0 flex-1 truncate">
            <strong>Blocked by Zoho Profile Policy</strong> — {b().host} isn't a Zoho site, so it wasn't opened in this client.
          </span>
          <For each={b().offers}>
            {(o) => (
              <button class="rounded-md bg-white px-2.5 py-0.5 font-medium ring-1 ring-amber-300 hover:bg-amber-100 dark:bg-amber-900/60 dark:ring-amber-600" onClick={() => ipc.blockedOpenIn(o)}>
                {label[o as keyof typeof label] ?? o}
              </button>
            )}
          </For>
          <button class="grid h-5 w-5 place-items-center rounded hover:bg-amber-200/60 dark:hover:bg-amber-800/60" aria-label="Dismiss" onClick={() => ipc.dismissBlocked()}>
            ✕
          </button>
        </div>
      )}
    </Show>
  );
}
