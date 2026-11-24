// The IPC types are generated from Rust (src-tauri/src/chrome.rs, ts-rs) into
// ./bindings by `make bindings`; `make check` fails if they are stale. Only
// friendlier names live here.
export type { ChromeState } from "./bindings/ChromeState";
export type { ProfileView as Profile } from "./bindings/ProfileView";
export type { TabView as Tab } from "./bindings/TabView";
export type { PageView as Page } from "./bindings/PageView";
export type { ErrorButton } from "./bindings/ErrorButton";
export type { ContentView as Content } from "./bindings/ContentView";
export type { BlockedView as Blocked } from "./bindings/BlockedView";
export type { AppView as ZohoApp } from "./bindings/AppView";
export type { DownloadView as Download } from "./bindings/DownloadView";
export type { Suggestion } from "./bindings/Suggestion";
