import { createSignal, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { useEvent } from "./events";
import { ipc } from "./ipc";

// ⌘F / ⌘G / ⇧⌘G. A strip between the tabs and the page (the page moves
// down; nothing covers it). WebKit says found / not found, never a count.
export function FindBar() {
  const [open, setOpen] = createSignal(false);
  const [text, setText] = createSignal("");
  const [found, setFound] = createSignal<boolean | null>(null);
  let input!: HTMLInputElement;
  // Closing hands the keyboard back to the page, as in 2.x.
  const close = () => {
    setOpen(false);
    ipc.findBar(false);
    ipc.focusPage();
  };

  const run = async (backwards = false) => {
    if (!text()) return setFound(null);
    setFound(await invoke<boolean>("find", { text: text(), backwards }));
  };
  const show = () => {
    setOpen(true);
    // Rust closes the bar on Esc wherever the keyboard is (see watch_escape).
    ipc.findBar(true);
    queueMicrotask(() => {
      input.focus();
      input.select();
    });
  };
  useEvent("find://open", show);
  useEvent("find://close", () => open() && close());
  useEvent("find://next", () => (open() ? run(false) : show()));
  useEvent("find://prev", () => (open() ? run(true) : show()));
  useEvent<string>("find://key", (k) => (k === "f" ? show() : run(k === "G")));

  return (
    <Show when={open()}>
      <div class="flex shrink-0 items-center gap-2 border-b border-black/10 bg-neutral-50 px-3 py-1.5 dark:border-white/10 dark:bg-neutral-900" role="search">
        <input
          ref={input}
          class="w-64 rounded-md bg-white px-2.5 py-0.5 ring-1 ring-black/15 dark:bg-neutral-800 dark:ring-white/15"
          classList={{ "ring-red-400": found() === false }}
          placeholder="Find in page"
          aria-label="Find in page"
          value={text()}
          onInput={(e) => {
            setText(e.currentTarget.value);
            run();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") run(e.shiftKey);
            if (e.key === "Escape") close();
          }}
        />
        <button class="rounded px-1.5 hover:bg-black/5 dark:hover:bg-white/10" aria-label="Previous match" onClick={() => run(true)}>‹</button>
        <button class="rounded px-1.5 hover:bg-black/5 dark:hover:bg-white/10" aria-label="Next match" onClick={() => run(false)}>›</button>
        <span class="text-[12px] text-neutral-500" aria-live="polite">{found() === false ? "Not found" : ""}</span>
        <span class="flex-1" />
        <button class="rounded px-2 hover:bg-black/5 dark:hover:bg-white/10" onClick={close}>Done</button>
      </div>
    </Show>
  );
}
