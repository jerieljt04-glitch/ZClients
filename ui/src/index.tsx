import { render } from "solid-js/web";
import "./index.css";
import { App } from "./App";
import { Palette } from "./Palette";
import { Suggest } from "./Suggest";

// Set by the host's initialization scripts (src-tauri/src/main.rs) in the
// palette and suggestions windows; absent in the chrome.
declare global {
  interface Window {
    __ZC_PALETTE__?: boolean;
    __ZC_SUGGEST__?: boolean;
  }
}

// One bundle, three windows: the chrome, the ⌘K palette and the address
// suggestions (both drawn above the native page view).
const view = window.__ZC_PALETTE__ ? "palette" : window.__ZC_SUGGEST__ ? "suggest" : "chrome";
if (view !== "chrome") document.body.classList.add("palette");
render(() => (view === "palette" ? <Palette /> : view === "suggest" ? <Suggest /> : <App />), document.getElementById("root")!);
