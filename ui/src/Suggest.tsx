import { createSignal, For, onMount } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { useEvent } from "./events";
import type { Suggestion as Item } from "./types";

// The suggestions list, in its own small window under the address field (so
// the page cannot cover it). The field keeps the keyboard; this only draws.
export function Suggest() {
  const [items, setItems] = createSignal<Item[]>([]);
  const [sel, setSel] = createSignal(-1);
  const take = (p: { items: Item[]; selected: number } | null) => {
    if (!p) return;
    setItems(p.items);
    setSel(p.selected);
  };
  useEvent<{ items: Item[]; selected: number }>("suggest://items", take);
  // The first list can arrive before this page has loaded: ask for it.
  onMount(async () => take(await invoke("last_suggestions")));
  return (
    <div class="p-1">
      <div class="overflow-hidden rounded-lg bg-white/95 py-1 shadow-xl ring-1 ring-black/10 backdrop-blur dark:bg-neutral-800/95 dark:text-neutral-100" role="listbox" aria-label="Suggestions">
        <For each={items()}>
          {(i, n) => (
            <div
              role="option"
              aria-selected={n() === sel()}
              class="mx-1 flex items-center gap-2 rounded-md px-2.5 py-1.5"
              classList={{ "bg-blue-600 text-white": n() === sel() }}
              onMouseDown={(e) => {
                e.preventDefault();
                invoke("pick_suggestion", { input: i.input });
              }}
            >
              <span class="h-3.5 w-3.5 shrink-0 rounded" style={{ background: i.color ?? "transparent" }}>{i.color ? "" : "⌕"}</span>
              <span class="truncate font-medium">{i.title}</span>
              <span class="ml-auto truncate pl-3 text-[11px] opacity-60">{i.detail}</span>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
