// The settings shell keeps keyboard focus on the page. A link inside a
// section ("Cambiar el atajo", "Ir a Transcripción") replaces the page it
// sits on, so focus moves to the new page's title instead of falling to
// <body>, where the next Tab would restart at the titlebar and a screen
// reader would hear nothing. Focus held anywhere else stays where it is.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const boot = vi.hoisted(() => ({ settings: { uiState: { sidebarCollapsed: false } }, update: vi.fn(() => Promise.resolve()) }));
vi.mock("../shared/bootstrap", () => ({ useSettings: () => [boot.settings, boot.update], reportClientError: () => {} }));

// Rust's events, delivered by the test (settings:navigate).
const rpc = vi.hoisted(() => ({ listeners: new Map<string, (p: unknown) => void>() }));
vi.mock("../shared/rpc", () => ({
  on: (event: string, cb: (p: unknown) => void) => {
    rpc.listeners.set(event, cb);
    return () => void rpc.listeners.delete(event);
  },
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isMaximized: () => Promise.resolve(false),
    onResized: () => Promise.resolve(() => {}),
    close: () => Promise.resolve(),
    minimize: () => Promise.resolve(),
    toggleMaximize: () => Promise.resolve(),
  }),
}));
vi.mock("../whatsnew/WhatsNewHost", () => ({ WhatsNewHost: () => null }));
vi.mock("./background", () => ({ useBackgroundAccess: () => {} }));

// Pages shaped like the real ones: a title, and links to other sections.
vi.mock("./sections/Transcription", async () => {
  const { SectionLink } = await import("./ShortcutChip");
  return {
    TranscriptionSection: () => (
      <>
        <h1>Transcripción</h1>
        <SectionLink to="hotkeys">Cambiar el atajo</SectionLink>
        <SectionLink to="sounds">Sonidos</SectionLink>
      </>
    ),
  };
});
vi.mock("./sections/Hotkeys", () => ({ HotkeysSection: () => <h1>Atajos</h1> }));
// A page with no title, like the notice a failed section leaves.
vi.mock("./sections/Sounds", () => ({ SoundsSection: () => <p>Sin título</p> }));
vi.mock("./sections/AppSection", () => ({ AppSection: () => null }));
vi.mock("./sections/Appearance", () => ({ AppearanceSection: () => null }));
vi.mock("./sections/Capture", () => ({ CaptureSection: () => null }));
vi.mock("./sections/Clipboard", () => ({ ClipboardSection: () => null }));
vi.mock("./sections/Diagnostics", () => ({ DiagnosticsSection: () => null }));
vi.mock("./sections/Dictionary", () => ({ DictionarySection: () => null }));
vi.mock("./sections/Extras", () => ({ ExtrasSection: () => null }));
vi.mock("./sections/History", () => ({ HistorySection: () => null }));
vi.mock("./sections/Power", () => ({ PowerSection: () => null }));
vi.mock("./sections/TranscribeFile", () => ({ TranscribeFileSection: () => null }));
vi.mock("./sections/Updates", () => ({ UpdatesSection: () => null, useUpdateState: () => null }));

import { SettingsApp } from "./App";

let root: Root;
let host: HTMLDivElement;
const scrollTo = Element.prototype.scrollTo;

beforeAll(() => {
  // jsdom does not scroll; each new page asks to go back to the top.
  Element.prototype.scrollTo = () => {};
});
afterAll(() => {
  Element.prototype.scrollTo = scrollTo;
});
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  // Liviano: no page fade or rail glide (jsdom has no Web Animations).
  document.documentElement.dataset.lite = "on";
  // Opens on Transcripción, not on the section a previous test left.
  localStorage.clear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  delete document.documentElement.dataset.lite;
});

const open = () => act(async () => root.render(<SettingsApp />));
const title = () => host.querySelector<HTMLElement>(".settings__content h1");
const pageLink = (text: string) => Array.from(host.querySelectorAll<HTMLButtonElement>(".settings__content button")).find((b) => b.textContent === text)!;
const navigate = (id: string) => act(async () => rpc.listeners.get("settings:navigate")!(id));
/** Enter on a focused button: the browser clicks it. */
const press = (el: HTMLElement) =>
  act(async () => {
    el.focus();
    el.click();
  });

describe("SettingsApp focus across sections", () => {
  it("moves focus to the new page's title when a link in the page opens another section", async () => {
    await open();
    await press(pageLink("Cambiar el atajo"));
    expect(title()?.textContent).toBe("Atajos");
    expect(document.activeElement).toBe(title());
  });

  it("moves focus to the new page's title when settings:navigate arrives while focus is in the page", async () => {
    await open();
    await act(async () => pageLink("Cambiar el atajo").focus());
    await navigate("hotkeys");
    expect(title()?.textContent).toBe("Atajos");
    expect(document.activeElement).toBe(title());
  });

  it("falls back to the page itself when the new page shows no title", async () => {
    await open();
    await press(pageLink("Sonidos"));
    expect(host.querySelector(".settings__content")?.textContent).toBe("Sin título");
    expect(document.activeElement).toBe(host.querySelector(".settings__content"));
  });

  it("leaves focus on the sidebar item that opened the section", async () => {
    await open();
    const item = host.querySelector<HTMLButtonElement>('.sidebar button[data-section="hotkeys"]')!;
    await press(item);
    expect(title()?.textContent).toBe("Atajos");
    expect(document.activeElement).toBe(item);
  });

  it("leaves focus in the search box when Enter opens the first match", async () => {
    await open();
    const box = host.querySelector<HTMLInputElement>('input[aria-label="Buscar ajustes"]')!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    await act(async () => {
      box.focus();
      setValue.call(box, "atajo");
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(title()?.textContent).toBe("Atajos");
    expect(document.activeElement).toBe(box);
  });

  it("leaves focus alone when settings:navigate arrives with nothing focused", async () => {
    await open();
    expect(document.activeElement).toBe(document.body);
    await navigate("hotkeys");
    expect(title()?.textContent).toBe("Atajos");
    expect(document.activeElement).toBe(document.body);
  });
});
