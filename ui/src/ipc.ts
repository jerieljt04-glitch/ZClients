import { invoke } from "@tauri-apps/api/core";
import type { ChromeState, Suggestion, ZohoApp } from "./types";

// The chrome's half of the IPC contract (plan doc, section 5.1). Rust re-checks
// everything: the chrome never decides what a page may load.
export const ipc = {
  state: () => invoke<ChromeState>("state"),
  zohoApps: () => invoke<ZohoApp[]>("zoho_apps"),
  mailProviders: () => invoke<[string, string][]>("mail_providers"),
  searchApps: (text: string) => invoke<number[]>("search_apps", { text }),
  selectProfile: (id: string) => invoke<void>("select_profile", { id }),
  selectTab: (profileId: string, tabId: string) => invoke<void>("select_tab", { profileId, tabId }),
  closeTab: (profileId: string, tabId: string) => invoke<void>("close_tab", { profileId, tabId }),
  newTab: () => invoke<void>("new_tab"),
  submitAddress: (text: string) => invoke<void>("submit_address", { text }),
  navigate: (action: "back" | "forward" | "reload" | "stop" | "home" | "next-tab" | "prev-tab") => invoke<void>("navigate", { action }),
  openApp: (index: number) => invoke<void>("open_app", { index }),
  openMeet: () => invoke<void>("open_meet"),
  openMailProvider: (url: string) => invoke<void>("open_mail_provider", { url }),
  errorAction: (tabId: string, action: string) => invoke<void>("error_action", { tabId, action }),
  setContentRect: (rect: { x: number; y: number; width: number; height: number }) => invoke<void>("set_content_rect", { rect }),
  chromeReady: () => invoke<void>("chrome_ready"),
  openSettings: () => invoke<void>("open_settings"),
  focusPage: () => invoke<void>("focus_page"),
  findBar: (open: boolean) => invoke<void>("find_bar", { open }),
  hidePalette: () => invoke<void>("hide_palette"),
  blockedOpenIn: (target: "mail" | "search") => invoke<void>("blocked_open_in", { target }),
  dismissBlocked: () => invoke<void>("dismiss_blocked"),
  clientSheet: (id: string | null) => invoke<void>("client_sheet", { id }),
  moveClient: (id: string, target: string) => invoke<void>("move_client", { id, target }),
  moveTab: (profileId: string, tabId: string, target: string) => invoke<void>("move_tab", { profileId, tabId, target }),
  contextMenu: (kind: "client" | "tab", id: string, profileId?: string) => invoke<void>("context_menu", { kind, id, profileId: profileId ?? null }),
  suggestions: (text: string) => invoke<Suggestion[]>("suggestions", { text }),
  showSuggestions: (x: number, y: number, width: number, payload: unknown) => invoke<void>("show_suggestions", { x, y, width, payload }),
  hideSuggestions: () => invoke<void>("hide_suggestions"),
};
