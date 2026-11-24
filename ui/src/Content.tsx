import { createEffect, createMemo, createResource, createSignal, For, Match, Show, Switch } from "solid-js";
import { matches, pick, query, setMatches } from "./query";
import { ipc } from "./ipc";
import type { ChromeState, Content as C, ZohoApp } from "./types";

// What shows where the page would be when there is no page: the Zoho app
// launcher (a new tab), the Email chooser, an error, or nothing at all. For a
// page, the native web view covers this element.
export function Content(props: { state: ChromeState }) {
  return (
    <Switch>
      <Match when={props.state.content.kind === "launcher" && (props.state.content as Extract<C, { kind: "launcher" }>)}>{(c) => <Launcher profileName={c().profileName} />}</Match>
      <Match when={props.state.content.kind === "mail"}>
        <MailChooser />
      </Match>
      <Match when={props.state.content.kind === "error" && (props.state.content as Extract<C, { kind: "error" }>)}>{(c) => <ErrorScreen error={c()} />}</Match>
      <Match when={props.state.content.kind === "empty"}>
        <div class="grid h-full place-items-center text-neutral-500">No client selected</div>
      </Match>
    </Switch>
  );
}

const [apps] = createResource(() => ipc.zohoApps());

function AppTile(props: { app: ZohoApp; picked?: boolean }) {
  return (
    <button
      class="flex items-center gap-2 rounded-lg px-2.5 py-2 text-left ring-1 ring-black/10 hover:bg-black/5 dark:ring-white/10 dark:hover:bg-white/5"
      classList={{ "ring-2 !ring-blue-500 bg-blue-500/10": props.picked }}
      aria-current={props.picked ? "true" : undefined}
      onClick={() => ipc.openApp(props.app.index)}
    >
      <span class="grid h-7 w-7 shrink-0 place-items-center rounded-md text-[11px] font-bold text-white" style={{ background: props.app.color }}>
        {props.app.name.slice(0, 2)}
      </span>
      <span class="truncate font-medium">{props.app.name}</span>
      <Show when={props.picked}>
        <span class="ml-auto pl-1 text-[11px] text-blue-600 dark:text-blue-400">↩︎</span>
      </Show>
    </button>
  );
}

// The new-tab page. Typing in the address bar finds the app: the best
// matches come first (names and the words people search with), the first is
// highlighted, ↑/↓ move, Return opens it. Nothing typed: every app by group.
function Launcher(props: { profileName: string }) {
  const [ranked] = createResource(query, async (q) => (q.trim() ? ipc.searchApps(q) : []));
  createEffect(() => setMatches(query().trim() ? (ranked() ?? []) : []));
  const byIndex = createMemo(() => new Map((apps() ?? []).map((a) => [a.index, a])));
  const found = createMemo(() => matches().map((i) => byIndex().get(i)).filter((a): a is ZohoApp => !!a));
  const groups = createMemo(() => {
    const m = new Map<string, ZohoApp[]>();
    for (const a of apps() ?? []) m.set(a.category, [...(m.get(a.category) ?? []), a]);
    return [...m.entries()];
  });
  return (
    <div class="h-full overflow-y-auto px-10 py-8">
      <div class="mx-auto max-w-4xl">
        <h1 class="text-2xl font-bold">Open a Zoho app</h1>
        <p class="mt-1 text-neutral-500">
          In {props.profileName}, with its own sign-in. Type an app's name in the address bar above (books, crm, desk, invoice…), then press Return.
        </p>
        <Show
          when={query().trim()}
          fallback={
            <For each={groups()}>
              {([category, list]) => (
                <section class="mt-6">
                  <h2 class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-neutral-500">{category}</h2>
                  <div class="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2">
                    <For each={list}>{(a) => <AppTile app={a} />}</For>
                  </div>
                </section>
              )}
            </For>
          }
        >
          <section class="mt-6" aria-live="polite">
            <h2 class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-neutral-500">
              Matches for “{query().trim()}” · ↑↓ to choose, Return to open
            </h2>
            <Show
              when={found().length}
              fallback={<p class="text-neutral-500">No Zoho app matches. Press Return to search Google for “{query().trim()}”.</p>}
            >
              <div class="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2">
                <For each={found()}>{(a, n) => <AppTile app={a} picked={n() === pick()} />}</For>
              </div>
            </Show>
          </section>
        </Show>
      </div>
    </div>
  );
}

const [providers] = createResource(() => ipc.mailProviders());

function MailChooser() {
  const [typed, setTyped] = createSignal("");
  return (
    <div class="grid h-full place-items-center">
      <div class="w-[460px]">
        <h1 class="text-[28px] font-bold">Open your email</h1>
        <p class="mt-1 text-neutral-500">Your work email, signed in separately from every client. Links in your messages open here, any website.</p>
        <div class="mt-5 grid grid-cols-2 gap-2.5">
          <For each={providers() ?? []}>
            {([name, url]) => (
              <button class="rounded-md bg-neutral-100 py-1.5 hover:bg-neutral-200 dark:bg-neutral-800 dark:hover:bg-neutral-700" onClick={() => ipc.openMailProvider(url)}>
                {name}
              </button>
            )}
          </For>
        </div>
        <form
          class="mt-6 flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (typed().trim()) ipc.openMailProvider(typed().trim());
          }}
        >
          <input
            class="flex-1 rounded-md px-2.5 py-1.5 ring-1 ring-black/15 dark:bg-neutral-800 dark:ring-white/15"
            placeholder="mail.example.com"
            aria-label="Another email service"
            value={typed()}
            onInput={(e) => setTyped(e.currentTarget.value)}
          />
          <button class="rounded-md bg-neutral-100 px-4 dark:bg-neutral-800">Open</button>
        </form>
      </div>
    </div>
  );
}

function ErrorScreen(props: { error: Extract<C, { kind: "error" }> }) {
  return (
    <div class="grid h-full place-items-center p-8">
      <div class="max-w-md text-center" role="alert">
        <div class="text-3xl">⚠︎</div>
        <h1 class="mt-2 text-xl font-bold">{props.error.title}</h1>
        <p class="mt-2 text-neutral-500">{props.error.message}</p>
        <div class="mt-5 flex justify-center gap-2">
          <button class="rounded-md bg-blue-600 px-4 py-1.5 font-semibold text-white" onClick={() => ipc.errorAction(props.error.tabId, props.error.primary.action)}>
            {props.error.primary.title}
          </button>
          <Show when={props.error.secondary}>
            {(s) => (
              <button class="rounded-md bg-neutral-100 px-4 py-1.5 dark:bg-neutral-800" onClick={() => ipc.errorAction(props.error.tabId, s().action)}>
                {s().title}
              </button>
            )}
          </Show>
        </div>
      </div>
    </div>
  );
}
