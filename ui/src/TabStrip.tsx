import { createSignal, For } from "solid-js";
import { state } from "./store";
import { ipc } from "./ipc";

export function TabStrip() {
  const profile = () => state()?.activeProfileId ?? "";
  const [dragging, setDragging] = createSignal<string | null>(null);
  return (
    <div class="flex h-9 shrink-0 items-end gap-1 overflow-x-auto border-b border-black/10 bg-neutral-50 px-2 dark:border-white/10 dark:bg-neutral-900" role="tablist">
      <For each={state()?.tabs ?? []}>
        {(t) => {
          const active = () => state()?.activeTabId === t.id;
          return (
            <div
              role="tab"
              aria-selected={active()}
              class="group mb-1 flex h-7 min-w-28 max-w-56 flex-1 items-center gap-1.5 rounded-md px-2.5"
              classList={{ "bg-white shadow-sm ring-1 ring-black/10 dark:bg-neutral-700 dark:ring-white/10": active(), "hover:bg-black/5 dark:hover:bg-white/5": !active() }}
              draggable={true}
              onDragStart={(e) => {
                setDragging(t.id);
                e.dataTransfer?.setData("text/plain", t.id);
              }}
              onDragOver={(e) => dragging() && e.preventDefault()}
              onDrop={(e) => {
                e.preventDefault();
                const from = dragging();
                setDragging(null);
                if (from && from !== t.id) ipc.moveTab(profile(), from, t.id);
              }}
              onDragEnd={() => setDragging(null)}
              onContextMenu={(e) => {
                e.preventDefault();
                ipc.contextMenu("tab", t.id, profile());
              }}
              onClick={() => ipc.selectTab(profile(), t.id)}
              onAuxClick={(e) => e.button === 1 && t.canClose && ipc.closeTab(profile(), t.id)}
              title={t.title}
            >
              {t.inCall && <span class="text-red-500" aria-label="In a call">●</span>}
              <span class="min-w-0 flex-1 truncate text-[12px]">{t.title}</span>
              {t.canClose && (
                <button
                  class="grid h-4 w-4 place-items-center rounded text-[11px] text-neutral-500 opacity-0 hover:bg-black/10 group-hover:opacity-100 dark:hover:bg-white/10"
                  classList={{ "opacity-100": active() }}
                  aria-label={`Close ${t.title}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    ipc.closeTab(profile(), t.id);
                  }}
                >
                  ✕
                </button>
              )}
            </div>
          );
        }}
      </For>
    </div>
  );
}
