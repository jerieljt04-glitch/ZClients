import { createSignal } from "solid-js";

// What is typed in the address bar while a new tab (the app launcher) is in
// front. The launcher filters on it; ↑/↓ in the field move `pick`; Return
// opens the picked app. Cleared when the tab or client changes, or on Esc.
export const [query, setQuery] = createSignal("");
export const [pick, setPick] = createSignal(0);
export const [matches, setMatches] = createSignal<number[]>([]);

/** Typed text that is an address, not an app name: it has a dot, slash or colon. */
export const looksLikeAddress = (t: string) => /[./:]/.test(t.trim());
