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
import { glideFrom, markerToggleFrames } from "./marker";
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
import { TranscribeFileSection } from "./sections/TranscribeFile";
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
  "transcribe-file": TranscribeFileSection,
  app: AppSection,
  power: PowerSection,
  updates: UpdatesSection,
  diagnostics: DiagnosticsSection,
};

const LAST_KEY = "ct.settings.section";
// A drawer settling: fast out of the gate, no overshoot (an overshoot
// slid the page past its place and back).
const DRAWER = "cubic-bezier(0.32, 0.72, 0, 1)";
const COLLAPSE_MS = 320;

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

/** Focus a page that replaced the one holding focus: its title, or the page
 *  itself when it shows none. Focus something else already took stays. */
function focusPage(page: HTMLElement | null | undefined): void {
  const holder = document.activeElement;
  if (!page || (holder && holder !== document.body && holder.isConnected)) return;
  const target = page.querySelector<HTMLElement>("h1") ?? page;
  if (!target.hasAttribute("tabindex")) target.tabIndex = -1;
  target.focus({ preventScroll: true });
}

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
  // The page is keyed by section, so a focused link or control on it leaves
  // with it: noted before the switch, the new page takes focus over.
  const focusInPage = useRef(false);

  const go = useCallback((id: SectionId) => {
    focusInPage.current = scrollRef.current?.contains(document.activeElement) ?? false;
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
  // Focus that was on the old page goes to the new page's title: left on
  // <body>, the next Tab restarts at the titlebar and a screen reader hears
  // nothing. Focus in the sidebar (search, an item) stays there.
  const prevSection = useRef(section);
  const [moved, setMoved] = useState(false);
  useLayoutEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
    const order = (id: SectionId) => SECTIONS.findIndex((s) => s.id === id);
    const dir = Math.sign(order(section) - order(prevSection.current));
    prevSection.current = section;
    if (dir !== 0) setMoved(true);
    if (dir !== 0 && focusInPage.current) focusPage(scrollRef.current?.firstElementChild as HTMLElement | null | undefined);
    focusInPage.current = false;
    if (dir !== 0 && !reducedMotion()) {
      scrollRef.current?.firstElementChild?.animate([{ opacity: 0, transform: `translateY(${dir > 0 ? 6 : -6}px)` }, { opacity: 1, transform: "none" }], {
        duration: 200,
        easing: "cubic-bezier(0.22, 1, 0.36, 1)",
      });
    }
  }, [section]);

  // Collapse: layout switches once, then everything glides from where it
  // is on screen (FLIP): the rail, the page, its content and each icon. A
  // toggle mid-glide starts from the current frame, never from the end.
  const glides = useRef<Animation[]>([]);
  const toggle = useCallback(() => {
    const side = sidebarRef.current;
    const content = scrollRef.current?.firstElementChild as HTMLElement | null | undefined;
    const icons = [...(side?.querySelectorAll<HTMLElement>(".nav-item__icon, .collapse-btn") ?? [])];
    const left = (el: Element | null | undefined) => el?.getBoundingClientRect().left ?? 0;
    const was = {
      bg: bgRef.current?.getBoundingClientRect().width ?? 0,
      main: left(mainRef.current),
      content: left(content),
      icons: icons.map((el) => el.getBoundingClientRect()),
    };
    const next = !collapsed;
    flushSync(() => setCollapsed(next));
    glides.current.forEach((g) => g.cancel());
    glides.current = [];
    const width = side?.getBoundingClientRect().width ?? 0;
    if (!reducedMotion() && was.bg && width) {
      const glide = { duration: COLLAPSE_MS, easing: DRAWER };
      const from = (el: Element | null | undefined, dx: number) => {
        if (el && Math.abs(dx) > 0.5) glides.current.push(el.animate([{ transform: `translateX(${dx}px)` }, { transform: "none" }], glide));
      };
      // Read every end position before any glide moves things.
      const now = { main: left(mainRef.current), content: left(content), icons: icons.map((el) => el.getBoundingClientRect()) };
      const mainShift = was.main - now.main;
      if (bgRef.current) glides.current.push(bgRef.current.animate([{ transform: `scaleX(${was.bg / width})` }, { transform: "scaleX(1)" }], glide));
      from(mainRef.current, mainShift);
      // The content re-centres in the wider page: start it where it was.
      from(content, was.content - now.content - mainShift);
      // Icons move on both axes: the group titles shrink when the rail
      // folds, so each icon also rises; gliding only sideways made them jump.
      icons.forEach((el, i) => {
        const start = glideFrom(was.icons[i], now.icons[i]);
        if (start) glides.current.push(el.animate([{ transform: start }, { transform: "none" }], glide));
      });
      side?.querySelector(".sidebar__marker")?.animate(markerToggleFrames(), { duration: COLLAPSE_MS });
      // Expanding: the names follow the rail open, top to bottom. Not on
      // window open, so the sidebar is already labelled when Settings appears.
      if (!next) {
        side?.querySelectorAll<HTMLElement>(".sidebar__search, .nav-group__title, .nav-item__label, .update-notice").forEach((el, i) =>
          el.animate([{ opacity: 0, transform: "translateX(-6px)" }, { opacity: 1, transform: "none" }], {
            duration: 240,
            delay: 70 + Math.min(i, 12) * 14,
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
