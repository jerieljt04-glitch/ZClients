import { createSignal, For, onCleanup, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { useEvent } from "./events";
import type { Download } from "./types";

// ⇧⌘J or a finished download: the core's download list in a panel above the
// page (the page moves down). Refreshed while open.
export function Downloads() {
  const [open, setOpen] = createSignal(false);
  const [items, setItems] = createSignal<Download[]>([]);
  let timer: number | undefined;
  const load = async () => setItems(await invoke<Download[]>("downloads"));
  const act = async (key: number, action: string) => {
    await invoke("download_action", { key, action });
    load();
  };
  const show = () => {
    setOpen(true);
    load();
    clearInterval(timer);
    timer = window.setInterval(load, 1000);
  };
  const hide = () => {
    setOpen(false);
    clearInterval(timer);
  };
  onCleanup(() => clearInterval(timer));
  useEvent("downloads://show", () => (open() ? hide() : show()));

  return (
    <Show when={open()}>
      <section class="max-h-56 shrink-0 overflow-y-auto border-b border-black/10 bg-neutral-50 px-3 py-2 dark:border-white/10 dark:bg-neutral-900" aria-label="Downloads">
        <div class="mb-1 flex items-center">
          <h2 class="flex-1 text-[11px] font-semibold uppercase tracking-wide text-neutral-500">Downloads</h2>
          <button class="rounded px-2 text-[12px] hover:bg-black/5 dark:hover:bg-white/10" onClick={() => act(0, "clear")}>Clear Finished</button>
          <button class="rounded px-2 text-[12px] hover:bg-black/5 dark:hover:bg-white/10" onClick={hide}>Done</button>
        </div>
        <Show when={items().length} fallback={<p class="py-2 text-neutral-500">No downloads yet.</p>}>
          <For each={items()}>
            {(d) => (
              <div class="flex items-center gap-2 border-t border-black/5 py-1.5 first:border-0 dark:border-white/5">
                <span class="min-w-0 flex-1">
                  <span class="block truncate font-medium">{d.name}</span>
                  <span class="block truncate text-[11px]" classList={{ "text-red-500": d.state === "failed", "text-neutral-500": d.state !== "failed" }}>{d.status}</span>
                </span>
                {d.state === "downloading" && <button class="rounded px-2 text-[12px] ring-1 ring-black/10 dark:ring-white/15" onClick={() => act(d.key, "cancel")}>Cancel</button>}
                {d.canRetry && <button class="rounded px-2 text-[12px] ring-1 ring-black/10 dark:ring-white/15" onClick={() => act(d.key, "retry")}>Retry</button>}
                {d.hasFile && d.state === "done" && <button class="rounded px-2 text-[12px] ring-1 ring-black/10 dark:ring-white/15" onClick={() => act(d.key, "open")}>Open</button>}
                {d.hasFile && <button class="rounded px-2 text-[12px] ring-1 ring-black/10 dark:ring-white/15" onClick={() => act(d.key, "reveal")}>Show in Finder</button>}
              </div>
            )}
          </For>
        </Show>
      </section>
    </Show>
  );
}
