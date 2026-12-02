import { createEffect, createMemo, createSignal, on, onCleanup, onMount, Show, type JSX } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import { state } from "./store";
import { ipc } from "./ipc";
import { Badge } from "./Sidebar";
import type { Suggestion } from "./types";
import { looksLikeAddress, matches, pick, query, setPick, setQuery } from "./query";

function IconButton(props: { label: string; disabled?: boolean; onClick: () => void; children: JSX.Element }) {
  return (
    <button
      class="grid h-7 w-7 place-items-center rounded-md text-[15px] text-neutral-600 hover:bg-black/5 disabled:opacity-30 dark:text-neutral-300 dark:hover:bg-white/10"
      aria-label={props.label}
      title={props.label}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      {props.children}
    </button>
  );
}

export function Toolbar(props: { sidebarOpen: boolean; onToggleSidebar: () => void }) {
  const [text, setText] = createSignal("");
  const [editing, setEditing] = createSignal(false);
  const [hits, setHits] = createSignal<Suggestion[]>([]);
  const [sel, setSel] = createSignal(-1);
  let input!: HTMLInputElement;
  let form!: HTMLFormElement;

  // Suggestions are drawn by a small window under the field (the page would
  // cover anything drawn here); the field keeps the keyboard.
  const showHits = (items = hits(), selected = sel()) => {
    if (!items.length) return ipc.hideSuggestions();
    const r = form.getBoundingClientRect();
    ipc.showSuggestions(r.left - 4, r.bottom, r.width + 8, { items, selected });
  };
  const closeHits = () => {
    setHits([]);
    setSel(-1);
    ipc.hideSuggestions();
  };
  let seq = 0;
  const lookUp = async (t: string) => {
    const mine = ++seq;
    const items = await ipc.suggestions(t);
    if (mine !== seq || !editing()) return;
    setHits(items);
    setSel(-1);
    showHits(items, -1);
  };
  const active = () => state()?.profiles.find((p) => p.id === state()?.activeProfileId);
  const onLauncher = () => state()?.content.kind === "launcher";
  // A new tab, another tab or another client: start the launcher afresh.
  // (Only when the tab really changes: the state is re-sent many times a
  // second while pages load, and must not wipe what is being typed.)
  const activeTab = createMemo(() => state()?.activeTabId ?? null);
  createEffect(
    on(activeTab, () => {
      setQuery("");
      setPick(0);
    }, { defer: true }),
  );
  const page = () => state()?.page;

  // Show where the tab is unless the user is typing (only when the address
  // or the editing state really changes, not on every state update).
  const address = createMemo(() => state()?.address ?? "");
  createEffect(() => {
    const a = address();
    if (!editing()) setText(a);
  });

  onMount(async () => {
    const un = await listen("focus://address", () => {
      input.focus();
      input.select();
    });
    // Test builds: type into the field without a keyboard (self-tests).
    const un3 = await listen<string>("test://type", (e) => {
      input.focus();
      input.value = e.payload;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    const un4 = await listen("test://submit", () => form.requestSubmit());
    onCleanup(() => {
      un3();
      un4();
    });
    const un2 = await listen("address://picked", () => {
      closeHits();
      input.blur();
    });
    onCleanup(() => {
      un();
      un2();
    });
  });

  return (
    <header data-tauri-drag-region class="flex h-11 shrink-0 items-center gap-1.5 border-b border-black/10 px-2 dark:border-white/10" classList={{ "pl-20": !props.sidebarOpen }}>
      <IconButton label={props.sidebarOpen ? "Hide Clients" : "Show Clients"} onClick={props.onToggleSidebar}>
        ◫
      </IconButton>
      <Show when={active()}>
        {(p) => (
          <span class="flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[12px] font-semibold" style={{ background: `${p().colorHex}33` }}>
            <Badge profile={p()} size={18} />
            <span class="max-w-36 truncate">{p().name}</span>
          </span>
        )}
      </Show>
      <IconButton label="Back" disabled={!page()?.canBack} onClick={() => ipc.navigate("back")}>
        ‹
      </IconButton>
      <IconButton label="Forward" disabled={!page()?.canForward} onClick={() => ipc.navigate("forward")}>
        ›
      </IconButton>
      <IconButton label={page()?.loading ? "Stop" : "Reload"} onClick={() => ipc.navigate(page()?.loading ? "stop" : "reload")}>
        {page()?.loading ? "×" : "↻"}
      </IconButton>
      <form
        ref={form}
        class="relative min-w-0 flex-1"
        onSubmit={(e) => {
          e.preventDefault();
          // A new tab: Return opens the highlighted Zoho app.
          const app = onLauncher() && query() ? matches()[pick()] : undefined;
          if (app !== undefined) {
            setQuery("");
            ipc.openApp(app);
            input.blur();
            return;
          }
          const chosen = hits()[sel()];
          const t = chosen ? chosen.input : text().trim();
          closeHits();
          if (t) ipc.submitAddress(t);
          input.blur();
        }}
      >
        <input
          ref={input}
          class="w-full rounded-md bg-neutral-100 px-3 py-1 outline-none ring-1 ring-transparent focus:bg-white focus:ring-2 focus:ring-blue-500 dark:bg-neutral-800 dark:focus:bg-neutral-900"
          aria-label="Address"
          placeholder="Search Zoho or enter address"
          spellcheck={false}
          value={text()}
          onFocus={() => setEditing(true)}
          onBlur={() => {
            setEditing(false);
            setText(state()?.address ?? "");
            closeHits();
          }}
          onInput={(e) => {
            const v = e.currentTarget.value;
            setText(v);
            if (onLauncher()) {
              // The launcher below filters as you type; no dropdown over it.
              setQuery(looksLikeAddress(v) ? "" : v);
              setPick(0);
              closeHits();
            } else lookUp(v);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              if (hits().length) return closeHits();
              if (query()) {
                setQuery("");
                setText("");
                return;
              }
              setText(state()?.address ?? "");
              input.blur();
              ipc.focusPage();
            }
            if ((e.key === "ArrowDown" || e.key === "ArrowUp") && onLauncher() && query() && matches().length) {
              e.preventDefault();
              const n = matches().length;
              setPick((p) => (e.key === "ArrowDown" ? (p + 1) % n : (p - 1 + n) % n));
              return;
            }
            if ((e.key === "ArrowDown" || e.key === "ArrowUp") && hits().length) {
              e.preventDefault();
              const n = hits().length;
              const next = e.key === "ArrowDown" ? (sel() + 1) % n : (sel() - 1 + n) % n;
              setSel(next);
              showHits(hits(), next);
            }
          }}
        />
        <Show when={page()?.loading}>
          <div class="pointer-events-none absolute bottom-0 left-1 h-0.5 rounded bg-blue-500 transition-[width]" style={{ width: `calc(${Math.max(5, (page()?.progress ?? 0) * 100)}% - 8px)` }} />
        </Show>
      </form>
      <button
        class="rounded-md bg-emerald-600 px-2.5 py-1 text-[12px] font-semibold text-white hover:bg-emerald-700 disabled:opacity-40"
        disabled={state()?.meetLocked}
        title={state()?.meetLocked ? "A meeting is already open" : "New Google Meet (⇧⌘M)"}
        onClick={() => ipc.openMeet()}
      >
        Meet
      </button>
      <IconButton label="New Tab (⌘T)" onClick={() => ipc.newTab()}>
        ＋
      </IconButton>
    </header>
  );
}
