import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { connect, state } from "./store";
import { ipc } from "./ipc";
import { Sidebar } from "./Sidebar";
import { Toolbar } from "./Toolbar";
import { TabStrip } from "./TabStrip";
import { Content } from "./Content";
import { BlockedBanner } from "./BlockedBanner";
import { FindBar } from "./FindBar";
import { Downloads } from "./Downloads";
import { useEvent } from "./events";

export function App() {
  const [sidebar, setSidebar] = createSignal(true);
  let content!: HTMLDivElement;
  useEvent("sidebar://toggle", () => setSidebar((v) => !v));

  onMount(() => {
    // The window is shown when the chrome has drawn. Not from requestAnimationFrame:
    // WebKit pauses it while the window is still hidden.
    connect().then(() => setTimeout(() => ipc.chromeReady(), 0));
    // Rust places the native page view exactly over this element.
    const send = () => {
      const r = content.getBoundingClientRect();
      ipc.setContentRect({ x: r.left, y: r.top, width: r.width, height: r.height });
    };
    // ⌃Tab / ⌃⇧Tab: the chrome's own web view keeps them from the menu when
    // it has the keyboard (the page's web view does not), so catch them here.
    const ctrlTab = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === "Tab" && !e.metaKey && !e.altKey) {
        e.preventDefault();
        ipc.navigate(e.shiftKey ? "prev-tab" : "next-tab");
      }
    };
    window.addEventListener("keydown", ctrlTab, true);
    onCleanup(() => window.removeEventListener("keydown", ctrlTab, true));
    // Esc belongs to the chrome's own fields (find, address, suggestions).
    // Let through, macOS gives it to the window, which leaves full screen.
    const keepEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape") e.preventDefault();
    };
    window.addEventListener("keydown", keepEsc, true);
    onCleanup(() => window.removeEventListener("keydown", keepEsc, true));
    const ro = new ResizeObserver(send);
    ro.observe(content);
    window.addEventListener("resize", send);
    onCleanup(() => {
      ro.disconnect();
      window.removeEventListener("resize", send);
    });
  });

  return (
    <div class="flex h-full bg-white text-neutral-900 dark:bg-neutral-900 dark:text-neutral-100">
      <Show when={sidebar()}>
        <Sidebar />
      </Show>
      <main class="flex min-w-0 flex-1 flex-col">
        <Toolbar sidebarOpen={sidebar()} onToggleSidebar={() => setSidebar((v) => !v)} />
        <TabStrip />
        <BlockedBanner />
        <FindBar />
        <Downloads />
        <div ref={content} class="relative min-h-0 flex-1">
          <Show when={state()}>{(s) => <Content state={s()} />}</Show>
        </div>
      </main>
    </div>
  );
}
