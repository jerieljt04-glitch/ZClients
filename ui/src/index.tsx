import { render } from "solid-js/web";
import "./index.css";
import { App } from "./App";
import { Palette } from "./Palette";
import { Suggest } from "./Suggest";

// One bundle, three windows: the chrome, the ⌘K palette and the address
// suggestions (both drawn above the native page view).
const w = window as any;
const view = w.__ZC_PALETTE__ ? "palette" : w.__ZC_SUGGEST__ ? "suggest" : "chrome";
if (view !== "chrome") document.body.classList.add("palette");
render(() => (view === "palette" ? <Palette /> : view === "suggest" ? <Suggest /> : <App />), document.getElementById("root")!);
