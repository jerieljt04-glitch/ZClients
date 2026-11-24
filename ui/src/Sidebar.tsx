import { createMemo, createSignal, For } from "solid-js";
import { state } from "./store";
import { ipc } from "./ipc";
import type { Profile } from "./types";

export function Badge(props: { profile: Profile; size?: number }) {
  const size = () => props.size ?? 28;
  return (
    <span
      class="grid shrink-0 place-items-center rounded-md font-semibold"
      style={{
        width: `${size()}px`,
        height: `${size()}px`,
        background: props.profile.colorHex,
        color: props.profile.glyphColor,
        "font-size": `${size() < 24 ? Math.max(9, size() * 0.5) : size() * 0.4}px`,
      }}
      aria-hidden="true"
    >
      {/* The client's symbol when it has one (drawn by macOS), else its initials (one on a small tile). */}
      {props.profile.symbolImage ? (
        <img src={props.profile.symbolImage} alt="" draggable={false} style={{ width: `${size() * 0.58}px`, height: `${size() * 0.58}px`, "object-fit": "contain" }} />
      ) : size() < 24 ? (
        props.profile.initials.slice(0, 1)
      ) : (
        props.profile.initials
      )}
    </span>
  );
}

export function Sidebar() {
  const [filter, setFilter] = createSignal("");
  const [dragging, setDragging] = createSignal<string | null>(null);
  const [over, setOver] = createSignal<string | null>(null);
  const rows = createMemo(() => (state()?.profiles ?? []).filter((p) => p.name.toLowerCase().includes(filter().toLowerCase())));
  const count = createMemo(() => (state()?.profiles ?? []).filter((p) => p.kind === "zoho").length);

  return (
    <aside class="flex w-[250px] shrink-0 flex-col border-r border-black/10 bg-neutral-100/90 dark:border-white/10 dark:bg-neutral-800/90">
      {/* Room for the traffic lights; drags the window. */}
      <div data-tauri-drag-region class="h-11 shrink-0" />
      <div class="px-3 pb-2">
        <div class="pb-1.5 text-[11px] font-semibold uppercase tracking-wide text-neutral-500">Clients</div>
        <input
          class="w-full rounded-md bg-white px-2.5 py-1 ring-1 ring-black/10 placeholder:text-neutral-400 dark:bg-neutral-700 dark:ring-white/10"
          placeholder="Search clients"
          aria-label="Search clients"
          value={filter()}
          onInput={(e) => setFilter(e.currentTarget.value)}
        />
      </div>
      <nav class="min-h-0 flex-1 overflow-y-auto px-2" aria-label="Clients">
        <For each={rows()}>
          {(p) => (
            <button
              class="mb-0.5 flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-black/5 dark:hover:bg-white/5"
              classList={{
                "bg-black/[.07] dark:bg-white/10": state()?.activeProfileId === p.id,
                "ring-2 ring-blue-500/60": over() === p.id && dragging() !== p.id,
                "opacity-50": dragging() === p.id,
              }}
              aria-current={state()?.activeProfileId === p.id ? "page" : undefined}
              draggable={p.kind === "zoho"}
              onDragStart={(e) => {
                setDragging(p.id);
                e.dataTransfer?.setData("text/plain", p.id);
              }}
              onDragOver={(e) => {
                if (dragging() && p.kind === "zoho") {
                  e.preventDefault();
                  setOver(p.id);
                }
              }}
              onDragLeave={() => setOver(null)}
              onDrop={(e) => {
                e.preventDefault();
                const from = dragging();
                setOver(null);
                setDragging(null);
                if (from && from !== p.id) ipc.moveClient(from, p.id);
              }}
              onDragEnd={() => {
                setDragging(null);
                setOver(null);
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                ipc.contextMenu("client", p.id);
              }}
              onClick={() => ipc.selectProfile(p.id)}
            >
              <Badge profile={p} />
              <span class="min-w-0">
                <span class="block truncate font-semibold">{p.name}</span>
                <span class="block truncate text-[11px] text-neutral-500">{p.subtitle}</span>
              </span>
            </button>
          )}
        </For>
      </nav>
      <div class="flex items-center justify-between border-t border-black/10 px-3 py-2 text-[11px] text-neutral-500 dark:border-white/10">
        <span>
          {count()} client{count() === 1 ? "" : "s"}
        </span>
        <span class="flex gap-3">
          <button class="font-medium text-blue-600 hover:text-blue-700 dark:text-blue-400" onClick={() => ipc.clientSheet(null)}>
            + New Client
          </button>
          <button class="hover:text-neutral-800 dark:hover:text-neutral-200" onClick={() => ipc.openSettings()}>
            Settings
          </button>
        </span>
      </div>
    </aside>
  );
}
