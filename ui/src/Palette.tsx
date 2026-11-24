import { createMemo, createSignal, For, onCleanup, onMount } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import { connect, state } from "./store";
import { ipc } from "./ipc";
import { Badge } from "./Sidebar";
import type { Profile } from "./types";

type Item = { key: string; label: string; detail: string; profile?: Profile; run: () => Promise<void> };

// ⌘K: clients, this client's tabs and the chrome's commands, in one list. It
// lives in its own window above the page (the page view would cover it), made
// on first use and closed after a minute unused.
export function Palette() {
  const [text, setText] = createSignal("");
  const [sel, setSel] = createSignal(0);
  let input!: HTMLInputElement;

  const items = createMemo<Item[]>(() => {
    const s = state();
    if (!s) return [];
    const profiles: Item[] = s.profiles.map((p) => ({ key: `p${p.id}`, label: p.name, detail: p.subtitle, profile: p, run: () => ipc.selectProfile(p.id) }));
    const tabs: Item[] = s.tabs.map((t) => ({ key: `t${t.id}`, label: t.title, detail: "Tab", run: () => ipc.selectTab(s.activeProfileId ?? "", t.id) }));
    const commands: Item[] = [
      { key: "c-new-tab", label: "New Tab", detail: "⌘T", run: () => ipc.newTab() },
      { key: "c-meet", label: "New Google Meet", detail: "⇧⌘M", run: () => ipc.openMeet() },
      { key: "c-settings", label: "Settings", detail: "⌘,", run: () => ipc.openSettings() },
    ];
    const q = text().trim().toLowerCase();
    return [...profiles, ...tabs, ...commands].filter((i) => !q || i.label.toLowerCase().includes(q));
  });

  const choose = async (i?: Item) => {
    setText("");
    setSel(0);
    await ipc.hidePalette();
    if (i) await i.run();
  };

  onMount(async () => {
    await connect();
    const un = await listen("palette://open", () => {
      setText("");
      setSel(0);
      input.focus();
    });
    onCleanup(un);
    window.addEventListener("blur", () => ipc.hidePalette());
    input.focus();
  });

  return (
    <div class="flex h-full items-start justify-center p-2">
      <div class="w-full overflow-hidden rounded-xl bg-white/95 shadow-2xl ring-1 ring-black/10 backdrop-blur dark:bg-neutral-800/95 dark:text-neutral-100" role="dialog" aria-label="Switch to client">
        <input
          ref={input}
          class="w-full bg-transparent px-4 py-3 text-[15px] outline-none"
          placeholder="Switch to a client, a tab or a command…"
          aria-label="Search"
          value={text()}
          onInput={(e) => {
            setText(e.currentTarget.value);
            setSel(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape") choose();
            if (e.key === "ArrowDown") setSel((s) => Math.min(s + 1, items().length - 1));
            if (e.key === "ArrowUp") setSel((s) => Math.max(s - 1, 0));
            if (e.key === "Enter") choose(items()[sel()]);
          }}
        />
        <div class="max-h-80 overflow-y-auto border-t border-black/10 py-1 dark:border-white/10" role="listbox">
          <For each={items()}>
            {(i, n) => (
              <div
                role="option"
                aria-selected={n() === sel()}
                class="mx-1 flex items-center gap-2.5 rounded-md px-3 py-1.5"
                classList={{ "bg-blue-600 text-white": n() === sel() }}
                onMouseMove={() => setSel(n())}
                onClick={() => choose(i)}
              >
                {i.profile ? <Badge profile={i.profile} size={20} /> : <span class="w-5" />}
                <span class="min-w-0 flex-1 truncate">{i.label}</span>
                <span class="text-[11px] opacity-60">{i.detail}</span>
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
