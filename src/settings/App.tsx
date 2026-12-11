// Settings window (S4, L1 section 2): custom titlebar, the "Riel de luz"
// sidebar, sections in Preferencias / Tu espacio / Aplicación, autosave.

import { lessMotion } from "../shared/motion";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentType } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { flushSync } from "react-dom";
import { reportClientError, useSettings } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import { useBackgroundAccess } from "./background";
import { SECTIONS, resolveSection, type SectionId } from "./sections";
import { readKeyState, settingsKeyAction } from "./keys";
import { markerToggleFrames } from "./marker";
import { onGoToSection } from "./nav";
import { SectionBoundary } from "./SectionBoundary";
import { Sidebar } from "./Sidebar";
import { Titlebar } from "./Titlebar";
import { AppSection } from "./sections/AppSection";
import { AppearanceSection } from "./sections/Appearance";
import { CaptureSection } from "./sections/Capture";
import { ClipboardSection } from "./sections/Clipboard";
import { DiagnosticsSection } from "./sections/Diagnostics";
import { DictionarySection } from "./sections/Dictionary";
import { ExtrasSection } from "./sections/Extras";
import { HistorySection } from "./sections/History";
import { HotkeysSection } from "./sections/Hotkeys";
import { PowerSection } from "./sections/Power";
import { SoundsSection } from "./sections/Sounds";
import { TranscriptionSection } from "./sections/Transcription";
import { UpdatesSection, useUpdateState } from "./sections/Updates";
import { WhatsNewHost } from "../whatsnew/WhatsNewHost";

const VIEWS: Record<SectionId, ComponentType> = {
  transcription: TranscriptionSection,
  appearance: AppearanceSection,
  hotkeys: HotkeysSection,
  capture: CaptureSection,
  sounds: SoundsSection,
  extras: ExtrasSection,
  dictionary: DictionarySection,
  history: HistorySection,
  clipboard: ClipboardSection,
  app: AppSection,
  power: PowerSection,
  updates: UpdatesSection,
  diagnostics: DiagnosticsSection,
};

const LAST_KEY = "ct.settings.section";
// The collapse settles like a mechanical detent (theme.css --ease-detent):
// a sub-pixel overshoot, never a bounce.
const DETENT = "cubic-bezier(0.3, 1.18, 0.5, 1)";
const COLLAPSE_MS = 340;

function initialSection(): SectionId {
  const params = new URLSearchParams(location.search);
  const fromUrl = resolveSection(params.get("section") ?? location.hash.slice(1));
  if (fromUrl) return fromUrl;
  try {
    return resolveSection(localStorage.getItem(LAST_KEY)) ?? "transcription";
  } catch {
    return "transcription";
  }
}

const reducedMotion = () => lessMotion();

export function SettingsApp() {
  const [settings, update] = useSettings();
  const [section, setSection] = useState<SectionId>(initialSection);
  const [collapsed, setCollapsed] = useState(settings.uiState.sidebarCollapsed);
  const updateState = useUpdateState();
  const sidebarRef = useRef<HTMLElement>(null);
  const bgRef = useRef<HTMLDivElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  useBackgroundAccess(settings);

  const go = useCallback((id: SectionId) => {
    setSection(id);
    try {
      localStorage.setItem(LAST_KEY, id);
    } catch {
      /* private storage unavailable */
    }
  }, []);

  useEffect(() => onGoToSection(go), [go]);

  useEffect(() => on<string>("settings:navigate", (id) => {
    const s = resolveSection(id);
    if (s) go(s);
  }), [go]);

  // New section: back to the top, then a short fade that drifts the way you
  // moved in the list (down the list → the page rises, up → it drops). Not
  // on mount: the window is shown mid-fade, so the page would appear faded.
  // The card and row stagger waits for the first move too (`is-initial`).
  const prevSection = useRef(section);
  const [moved, setMoved] = useState(false);
  useLayoutEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
    const order = (id: SectionId) => SECTIONS.findIndex((s) => s.id === id);
    const dir = Math.sign(order(section) - order(prevSection.current));
    prevSection.current = section;
    if (dir !== 0) setMoved(true);
    if (dir !== 0 && !reducedMotion()) {
      scrollRef.current?.firstElementChild?.animate([{ opacity: 0, transform: `translateY(${dir > 0 ? 6 : -6}px)` }, { opacity: 1, transform: "none" }], {
        duration: 200,
        easing: "cubic-bezier(0.22, 1, 0.36, 1)",
      });
    }
  }, [section]);

  // Liquid collapse: layout switches once, then FLIP into a detent.
  const toggle = useCallback(() => {
    const before = sidebarRef.current?.getBoundingClientRect().width ?? 0;
    const next = !collapsed;
    flushSync(() => setCollapsed(next));
    const after = sidebarRef.current?.getBoundingClientRect().width ?? 0;
    if (!reducedMotion() && before && after) {
      bgRef.current?.animate([{ transform: `scaleX(${before / after})` }, { transform: "scaleX(1)" }], { duration: COLLAPSE_MS, easing: DETENT });
      mainRef.current?.animate([{ transform: `translateX(${before - after}px)` }, { transform: "none" }], { duration: COLLAPSE_MS, easing: DETENT });
      sidebarRef.current?.animate([{ opacity: 0.92 }, { opacity: 1 }], { duration: 220 });
      sidebarRef.current?.querySelector(".sidebar__marker")?.animate(markerToggleFrames(), { duration: COLLAPSE_MS });
      // Expanding: the names slide in after the rail opens. Not on window
      // open, so the sidebar is already labelled when Settings appears.
      if (!next) {
        sidebarRef.current?.querySelectorAll<HTMLElement>(".nav-item__label").forEach((el) =>
          el.animate([{ opacity: 0, transform: "translateX(-4px)" }, { opacity: 1, transform: "none" }], {
            duration: 260,
            delay: 90,
            easing: "cubic-bezier(0.22, 1, 0.36, 1)",
            fill: "backwards",
          }),
        );
      }
    }
    void update({ uiState: { sidebarCollapsed: next } }).catch(() => {});
  }, [collapsed, update]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const ctrl = e.ctrlKey || e.metaKey;
      if (ctrl && e.key.toLowerCase() === "f") {
        e.preventDefault();
        if (collapsed) toggle();
        requestAnimationFrame(() => searchRef.current?.focus());
      } else if (ctrl && e.key.toLowerCase() === "b") {
        e.preventDefault();
        toggle();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [collapsed, toggle]);

  // Esc and Ctrl+W close the window like the titlebar's close button. Capture
  // phase, so the search box still holds its text when Esc arrives (the box
  // clears itself on that same key, and then Esc must not also close).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (settingsKeyAction(e, readKeyState(document, e.target instanceof Element ? e.target : null, searchRef.current)) !== "close") return;
      e.preventDefault();
      void getCurrentWindow().close().catch(() => {});
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const View = VIEWS[section];
  const title = SECTIONS.find((s) => s.id === section)?.title;

  return (
    <div className="settings">
      <WhatsNewHost />
      <Titlebar title={title} />
      <div className={`settings__body ${collapsed ? "is-collapsed" : ""}`}>
        <Sidebar ref={sidebarRef} bgRef={bgRef} searchRef={searchRef} active={section} collapsed={collapsed} update={updateState} onSelect={go} onToggle={toggle} />
        <main ref={mainRef} className="settings__main">
          <div ref={scrollRef} className="settings__scroll">
            <div className={`settings__content${moved ? "" : " is-initial"}`} key={section}>
              <SectionBoundary onError={reportClientError}>
                <View />
              </SectionBoundary>
            </div>
          </div>
        </main>
      </div>
    </div>
  );
}
