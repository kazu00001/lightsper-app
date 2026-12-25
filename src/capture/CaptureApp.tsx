// One overlay per monitor (`capture.html?m=<index>`). Lightshot-style frame:
// frozen screen, dim outside the selection, thin border, round handles,
// "W × H" label, tools bar docked right, actions bar docked below.
//
// Latency rules: the page is prewarmed and only reacts to `capture:begin`;
// nothing animates while idle; pointer moves are coalesced into one
// requestAnimationFrame while dragging; the annotation canvas is redrawn
// only when something changed.

import { app as appApi } from "../shared/api";
import { useSettings } from "../shared/bootstrap";
import { ctUrl, on } from "../shared/rpc";
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, MousePointer2 } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { captureApi, EV_AIM, EV_BEGIN, EV_CLAIM, EV_END, type Begin, type OutputAction } from "./api";
import { flatten } from "./flatten";
import { cancelPlan } from "./drag";
import { describeError, friendlyMessage } from "./errors";
import {
  clampBar,
  clampRect,
  dockToolbars,
  fitImage,
  fromImagePx,
  screenFrame,
  HANDLES,
  handlePoints,
  hitHandle,
  intersectRect,
  moveRect,
  normRect,
  rectContains,
  resizeRect,
  sizeLabelPos,
  tipAlign,
  toImagePx,
  windowAt,
  type Handle,
  type Point,
  type Rect,
  type Size,
} from "./geometry";
import { History } from "./history";
import { annBounds, drawAnn, hitAnn, measureText, stepNumbers, stepRadiusFor, textFont, textSizeFor, TEXT_LINE, translateAnn, type Ann, type ShapeKind } from "./shapes";
import { ActionsBar, COLORS, SHAPES, STEP_TOOL, ToolsBar, TOOLS, TOOLS_AFTER, type TipSide, type Tool } from "./Toolbars";
import { loadCollapsed, saveCollapsed } from "./prefs";
import { screenChoices, SIDE_TEXT, type Side } from "./screens";

type Phase = "idle" | "selecting" | "edit";
type Drag =
  | { kind: "new"; start: Point; prevSel: Rect | null; prevEdit: boolean }
  | { kind: "move"; start: Point; orig: Rect }
  | { kind: "resize"; handle: Handle; orig: Rect }
  | { kind: "draw"; ann: Ann; start: Point }
  | { kind: "moveAnn"; start: Point; orig: Ann; moved: boolean }
  | { kind: "bar"; which: "tools" | "actions"; offset: Point; size: Size };

const MIN_SEL = 4;
/** Window detection off (or nothing to offer): one stable empty list. */
const NO_WINDOWS: Rect[] = [];
/** Video picker screen height (the 84px row and max-height in capture.css). */
const MONITOR_SCREEN_H = 84;
const HANDLE_HIT = 10;
const DEFAULT_COLOR = COLORS[0];
const DEFAULT_STROKE = 4;
// x: room for the 46px vertical tools bar plus its 8px gap and 8px margin,
// so a wide image keeps the bar beside it instead of on top of it.
const EDITOR_PAD = { x: 64, top: 64, bottom: 96 };
const CURSORS: Record<Handle, string> = {
  nw: "nwse-resize",
  se: "nwse-resize",
  ne: "nesw-resize",
  sw: "nesw-resize",
  n: "ns-resize",
  s: "ns-resize",
  e: "ew-resize",
  w: "ew-resize",
};

let seq = 0;
const newId = () => `a${++seq}`;

const SIDE_ICONS: Record<Side, ReactNode> = {
  left: <ArrowLeft size={22} />,
  right: <ArrowRight size={22} />,
  up: <ArrowUp size={22} />,
  down: <ArrowDown size={22} />,
};
const monitorIndex = Number(new URLSearchParams(location.search).get("m") ?? "0") || 0;

function viewportSize(): Size {
  return { w: window.innerWidth, h: window.innerHeight };
}

/** The viewport a session lays out in. A hidden overlay waits as a tiny
 *  window and grows to its monitor as it shows, so the session can arrive
 *  before the page sees its new size: then the monitor's size is used. */
function sessionViewport(b: Begin): Size {
  const vp = viewportSize();
  const m = b.monitors.find((x) => x.index === b.monitor);
  if (!m || b.scale <= 0) return vp;
  const full = { w: Math.round(m.width / b.scale), h: Math.round(m.height / b.scale) };
  return vp.w < full.w / 2 || vp.h < full.h / 2 ? full : vp;
}

/** Where the frozen image is drawn, its px per CSS px, and the selection bounds. */
function computeLayout(s: Begin | null, vp: Size): { frame: Rect; scale: number; bounds: Rect } {
  const full = { x: 0, y: 0, w: vp.w, h: vp.h };
  if (!s || !s.image) return { frame: full, scale: window.devicePixelRatio || 1, bounds: full };
  const [iw, ih] = s.image;
  if (s.mode === "editor") {
    const { frame, scale } = fitImage({ w: iw, h: ih }, vp, window.devicePixelRatio || 1, EDITOR_PAD);
    return { frame, scale, bounds: frame };
  }
  return { ...screenFrame({ w: iw, h: ih }, vp, window.devicePixelRatio || 1), bounds: full };
}

/** "W × H" label: the image px that Copy and Save produce for `sel`, clipped
 *  to the image and rounded edge by edge like the output (w × scale alone can
 *  read one px more at 125/150/175 %). Each axis is clipped on its own, so a
 *  selection that is still flat while it is drawn keeps reading its width. */
function sizeLabel(sel: Rect, frame: Rect, scale: number): string {
  const x = Math.max(sel.x, frame.x);
  const y = Math.max(sel.y, frame.y);
  const w = Math.max(0, Math.min(sel.x + sel.w, frame.x + frame.w) - x);
  const h = Math.max(0, Math.min(sel.y + sel.h, frame.y + frame.h) - y);
  const px = toImagePx({ x, y, w, h }, frame, scale);
  return `${px.w} × ${px.h}`;
}

function snap45(a: Point, b: Point): Point {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const ang = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4);
  const len = Math.hypot(dx, dy);
  return { x: a.x + Math.cos(ang) * len, y: a.y + Math.sin(ang) * len };
}

function squareFrom(a: Point, b: Point): Point {
  const s = Math.max(Math.abs(b.x - a.x), Math.abs(b.y - a.y));
  return { x: a.x + Math.sign(b.x - a.x || 1) * s, y: a.y + Math.sign(b.y - a.y || 1) * s };
}

function meaningful(a: Ann): boolean {
  switch (a.kind) {
    case "pen":
    case "highlighter":
      return a.points.length > 0;
    case "line":
    case "arrow":
      return Math.hypot(a.b.x - a.a.x, a.b.y - a.a.y) >= 3;
    case "text":
      return a.text.trim().length > 0;
    case "step":
      return true;
    default:
      return a.box.w >= 3 && a.box.h >= 3;
  }
}

export function CaptureApp() {
  const [settings, updateSettings] = useSettings();
  const [session, setSession] = useState<Begin | null>(null);
  // Screen the whole-screen panel points at, on whichever overlay it is.
  const [aim, setAim] = useState<number | null>(null);
  const [imgReady, setImgReady] = useState(false);
  const [viewport, setViewport] = useState<Size>(viewportSize);
  const [phase, setPhase] = useState<Phase>("idle");
  const [sel, setSel] = useState<Rect | null>(null);
  const [tool, setToolState] = useState<Tool>("pointer");
  const [shape, setShape] = useState<ShapeKind>("rect");
  const [color, setColor] = useState(settings.uiState.captureColor ?? DEFAULT_COLOR);
  const [stroke, setStroke] = useState(settings.uiState.captureStroke ?? DEFAULT_STROKE);
  const [anns, setAnns] = useState<Ann[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [textEdit, setTextEdit] = useState<{ at: Point; text: string; replace: Ann | null } | null>(null);
  const [free, setFree] = useState<{ tools: Point | null; actions: Point | null }>({ tools: null, actions: null });
  const [collapsed, setCollapsed] = useState(loadCollapsed);
  const [barSizes, setBarSizes] = useState({ tools: { w: 0, h: 0 }, actions: { w: 0, h: 0 } });
  const [busy, setBusy] = useState(false);
  const [outsideTick, setOutsideTick] = useState(0);
  const [videoHover, setVideoHover] = useState(false);
  /** "Copiar texto" (S5) is reading the selection. */
  const [reading, setReading] = useState(false);
  /** Window detection (S4): the window under the mouse while nothing is selected. */
  const [hoverWin, setHoverWin] = useState<Rect | null>(null);
  const [{ canUndo, canRedo }, setUndoState] = useState({ canUndo: false, canRedo: false });

  const orientation = settings.uiState.captureToolbarOrientation ?? "vertical";
  const selectionColor = settings.capture.selectionColor || "#ffffff";
  // Optional extras (off by default), read live from the settings.
  const stepOn = !!settings.capture.stepTool;
  const winOn = !!settings.capture.windowDetect;
  const ocrOn = !!settings.capture.ocr;

  const rootRef = useRef<HTMLDivElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const toolsRef = useRef<HTMLDivElement>(null);
  const actionsRef = useRef<HTMLDivElement>(null);
  const textRef = useRef<HTMLTextAreaElement>(null);
  /** Something is painted on the annotation canvas. */
  const canvasPainted = useRef(false);
  const history = useRef(new History<Ann[]>([]));
  const drag = useRef<Drag | null>(null);
  const pending = useRef<{ p: Point; shift: boolean; pts: Point[] } | null>(null);
  const raf = useRef(0);
  const sessionRef = useRef<Begin | null>(null);
  sessionRef.current = session;

  const layout = useMemo(() => computeLayout(session, viewport), [session, viewport]);
  const mode = session?.mode ?? "image";
  // The editor's selection is the whole image. `begin` may have placed it for
  // an estimated viewport (see sessionViewport): follow the real one.
  useLayoutEffect(() => {
    if (session?.mode === "editor") setSel(layout.frame);
  }, [session, layout]);
  const drawing = tool !== "pointer";
  // Windows a click can take (CSS px, front to back); empty while off.
  const wins = useMemo(
    () => (winOn && session?.mode === "image" && session.windows?.length ? session.windows.map((r) => fromImagePx(r, layout.frame, layout.scale)) : NO_WINDOWS),
    [winOn, session, layout],
  );

  // Latest values for imperative handlers (pointer, keyboard, canvas).
  const live = useRef({ sel, anns, layout, phase, tool, shape, color, stroke, selectedId, textEdit, busy, reading, free, settings, wins });
  live.current = { sel, anns, layout, phase, tool, shape, color, stroke, selectedId, textEdit, busy, reading, free, settings, wins };

  // ------------------------------------------------------------ session ----

  const resetEditing = useCallback(() => {
    drag.current = null;
    pending.current = null;
    history.current.reset([]);
    setUndoState({ canUndo: false, canRedo: false });
    setAnns([]);
    setSelectedId(null);
    setTextEdit(null);
    setSel(null);
    setPhase("idle");
    setToolState("pointer");
    setHoverWin(null);
  }, []);

  const begin = useCallback(
    (b: Begin) => {
      if (b.monitor !== monitorIndex) return;
      resetEditing();
      setFree({ tools: null, actions: null });
      setBusy(false);
      setReading(false);
      setImgReady(false);
      setVideoHover(b.focused);
      setAim(null);
      const vp = sessionViewport(b);
      setViewport(vp);
      setSession(b);
      if (b.mode === "editor") {
        // The whole image is the selection; frame locked to it.
        setSel(computeLayout(b, vp).frame);
        setPhase("edit");
      }
      const img = imgRef.current;
      if (img && b.framePath) {
        img.src = ctUrl(b.framePath);
        img
          .decode()
          .then(() => {
            if (sessionRef.current?.gen === b.gen) setImgReady(true);
          })
          .catch(() => {
            if (sessionRef.current?.gen !== b.gen) return;
            void appApi.toast("No se pudo mostrar la captura. Probá de nuevo.", "error");
            void captureApi.cancel(b.gen);
          });
      }
    },
    [resetEditing],
  );

  const end = useCallback(
    (gen: number) => {
      if (sessionRef.current && sessionRef.current.gen !== gen) return;
      resetEditing();
      setSession(null);
      setBusy(false);
      setReading(false);
      setImgReady(false);
      imgRef.current?.removeAttribute("src");
      // A busy cursor set while reading must not greet the next capture.
      if (rootRef.current) rootRef.current.style.cursor = "";
      // Report once the empty state is on screen, so the next show never
      // flashes this capture.
      requestAnimationFrame(() => requestAnimationFrame(() => void captureApi.overlayCleared(gen, monitorIndex).catch(() => {})));
    },
    [resetEditing],
  );

  useEffect(() => {
    const offBegin = on<Begin>(EV_BEGIN, begin);
    const offEnd = on<{ gen: number }>(EV_END, (e) => end(e.gen));
    const offClaim = on<{ gen: number; monitor: number }>(EV_CLAIM, (e) => {
      if (e.gen === sessionRef.current?.gen && e.monitor !== monitorIndex) resetEditing();
    });
    const offAim = on<{ gen: number; monitor: number | null }>(EV_AIM, (e) => {
      if (e.gen === sessionRef.current?.gen) setAim(e.monitor);
    });
    // A session may have begun before this page listened.
    void captureApi.current(monitorIndex).then((b) => b && !sessionRef.current && begin(b)).catch(() => {});
    const onResize = () => setViewport(viewportSize());
    window.addEventListener("resize", onResize);
    return () => {
      offBegin();
      offEnd();
      offClaim();
      offAim();
      window.removeEventListener("resize", onResize);
    };
  }, [begin, end, resetEditing]);

  // Window detection: mark the window under the mouse as soon as the capture
  // opens, before the first mouse move.
  useEffect(() => {
    if (!session || !wins.length) {
      setHoverWin(null);
      return;
    }
    const [cx, cy] = session.cursor;
    setHoverWin(windowAt(wins, { x: layout.frame.x + cx / layout.scale, y: layout.frame.y + cy / layout.scale }));
  }, [session, wins, layout]);

  // Report "visible" after the frozen frame is decoded and painted.
  useEffect(() => {
    if (!session) return;
    if (session.mode !== "video" && !imgReady) return;
    let r2 = 0;
    const r1 = requestAnimationFrame(() => {
      r2 = requestAnimationFrame(() => void captureApi.overlayReady(session.gen, monitorIndex).catch(() => {}));
    });
    return () => {
      cancelAnimationFrame(r1);
      cancelAnimationFrame(r2);
    };
  }, [session, imgReady]);

  // ------------------------------------------------------------- canvas ----

  const redraw = useCallback(() => {
    const c = canvasRef.current;
    if (!c) return;
    const g = c.getContext("2d");
    if (!g) return;
    const dpr = window.devicePixelRatio || 1;
    const { sel, anns, layout, selectedId, textEdit } = live.current;
    const d = drag.current;
    const list = anns.filter((a) => a.id !== textEdit?.replace?.id);
    const draft = d?.kind === "draw" ? d.ann : null;
    const empty = !list.length && !draft;
    // Every selection-drag frame lands here: clearing a blank full-screen
    // canvas would still make the compositor upload it again.
    if (empty && !canvasPainted.current) return;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, c.width, c.height);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    canvasPainted.current = !empty;
    if (empty) return;
    const src = { img: imgRef.current, frame: layout.frame, scale: layout.scale };
    const nums = stepNumbers(anns);
    g.save();
    const clip = sel ? intersectRect(sel, layout.frame) : null;
    if (clip) {
      g.beginPath();
      g.rect(clip.x, clip.y, clip.w, clip.h);
      g.clip();
    }
    for (const a of list) drawAnn(g, a, src, nums.get(a.id));
    if (draft) drawAnn(g, draft, src, nums.size + 1);
    g.restore();
    const picked = selectedId ? list.find((a) => a.id === selectedId) : null;
    if (picked) {
      const b = annBounds(picked);
      g.save();
      g.setLineDash([4, 3]);
      g.lineWidth = 1;
      g.strokeStyle = "rgba(255,255,255,0.95)";
      g.strokeRect(b.x - 4.5, b.y - 4.5, b.w + 9, b.h + 9);
      g.strokeStyle = "rgba(0,0,0,0.55)";
      g.lineDashOffset = 3.5;
      g.strokeRect(b.x - 4.5, b.y - 4.5, b.w + 9, b.h + 9);
      g.restore();
    }
  }, []);

  useLayoutEffect(() => {
    const c = canvasRef.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = Math.round(viewport.w * dpr);
    c.height = Math.round(viewport.h * dpr);
    canvasPainted.current = false; // sizing a canvas blanks it
    redraw();
  }, [viewport, redraw]);

  // Layout effect: the canvas repaints in the same commit as the DOM it
  // belongs to (a drag frame commits synchronously, see apply()).
  useLayoutEffect(() => {
    redraw();
  }, [anns, sel, selectedId, textEdit, imgReady, layout, redraw]);

  // ------------------------------------------------------------ history ----

  const commit = useCallback((next: Ann[]) => {
    history.current.push(next);
    setAnns(next);
    setUndoState({ canUndo: history.current.canUndo, canRedo: history.current.canRedo });
  }, []);
  const undo = useCallback(() => {
    setAnns(history.current.undo());
    setSelectedId(null);
    setUndoState({ canUndo: history.current.canUndo, canRedo: history.current.canRedo });
  }, []);
  const redo = useCallback(() => {
    setAnns(history.current.redo());
    setSelectedId(null);
    setUndoState({ canUndo: history.current.canUndo, canRedo: history.current.canRedo });
  }, []);
  const deleteSelected = useCallback(() => {
    const { selectedId, anns } = live.current;
    if (!selectedId) return;
    commit(anns.filter((a) => a.id !== selectedId));
    setSelectedId(null);
  }, [commit]);
  const clearAll = useCallback(() => {
    if (!live.current.anns.length) return;
    commit([]);
    setSelectedId(null);
  }, [commit]);

  // --------------------------------------------------------- text tool ----

  const commitText = useCallback(() => {
    const te = live.current.textEdit;
    if (!te) return;
    const text = (textRef.current?.value ?? te.text).replace(/\s+$/, "");
    const { anns, color, stroke } = live.current;
    const base = te.replace ? anns.filter((a) => a.id !== te.replace!.id) : anns;
    const g = canvasRef.current?.getContext("2d");
    let next: Ann[] | null = null;
    if (text.trim() && g) {
      const size = te.replace?.kind === "text" ? te.replace.size : textSizeFor(stroke);
      const c = te.replace?.kind === "text" ? te.replace.color : color;
      const { w, h } = measureText(g, text, size);
      next = [...base, { id: te.replace?.id ?? newId(), kind: "text", color: c, size, at: te.at, text, w, h }];
    } else if (te.replace) {
      next = base;
    }
    if (next) commit(next);
    // Synchronously visible to callers in the same tick (copy right after typing;
    // the blur that follows the unmount becomes a no-op).
    live.current = { ...live.current, anns: next ?? anns, textEdit: null };
    setTextEdit(null);
  }, [commit]);

  useEffect(() => {
    if (textEdit) requestAnimationFrame(() => textRef.current?.focus());
  }, [textEdit?.at.x, textEdit?.at.y]); // eslint-disable-line react-hooks/exhaustive-deps

  // ------------------------------------------------------------- output ----

  const finish = useCallback(async (action: OutputAction, tKey = performance.now()) => {
    const s = sessionRef.current;
    const img = imgRef.current;
    if (live.current.textEdit) commitText();
    const { sel, layout, busy } = live.current;
    if (!s || !sel || busy || s.mode === "video") return;
    const clip = intersectRect(sel, layout.frame);
    if (!clip) return;
    setBusy(true);
    const anns = live.current.anns;
    try {
      if (!anns.length || !img) {
        const res = await captureApi.output(s.gen, monitorIndex, action, toImagePx(clip, layout.frame, layout.scale), performance.now() - tKey);
        if (res.status !== "done") setBusy(false);
        return;
      }
      // Hide first, then flatten (the page keeps running while off screen).
      await captureApi.dismiss(s.gen, performance.now() - tKey, action === "copy");
      const out = flatten(img, anns, clip, layout.frame, layout.scale);
      if (!out) throw new Error("empty");
      const res = await captureApi.outputPixels(out.data, s.gen, action, out.w, out.h, performance.now() - tKey);
      if (res.status !== "done") setBusy(false);
    } catch (e) {
      setBusy(false);
      if (sessionRef.current?.gen !== s.gen) return;
      void captureApi.restore(s.gen);
      void captureApi.pageError("output", describeError(e)).catch(() => {});
      void appApi.toast(friendlyMessage(e), "error");
    }
  }, [commitText]);

  // Optional "Copiar texto" (S5): Rust reads the frozen frame inside the
  // selection (annotations aside, but areas hidden with Difuminar are left
  // out), copies the text and closes the capture. The bars stay up, marked
  // busy, and Escape cancels.
  const readText = useCallback(async () => {
    const s = sessionRef.current;
    if (live.current.textEdit) commitText();
    const { sel, layout, busy, anns } = live.current;
    if (!s || !sel || busy || s.mode === "video") return;
    const clip = intersectRect(sel, layout.frame);
    if (!clip) return;
    const masks = anns.flatMap((a) => {
      const r = a.kind === "blur" ? intersectRect(a.box, clip) : null;
      return r ? [toImagePx(r, layout.frame, layout.scale)] : [];
    });
    setBusy(true);
    setReading(true);
    // At once, not on the next mouse move.
    if (rootRef.current) rootRef.current.style.cursor = "progress";
    const done = () => {
      setBusy(false);
      setReading(false);
      // Back to the stylesheet's cursor; the next move refines it.
      if (rootRef.current) rootRef.current.style.cursor = "";
    };
    try {
      const res = await captureApi.ocr(s.gen, monitorIndex, toImagePx(clip, layout.frame, layout.scale), masks);
      if (res.status === "done") return;
      done();
      if (sessionRef.current?.gen !== s.gen) return;
      void appApi.toast("No hay texto en el recuadro. Probá con un área más grande o más nítida.", "info");
    } catch (e) {
      done();
      if (sessionRef.current?.gen !== s.gen) return;
      void captureApi.pageError("ocr", describeError(e)).catch(() => {});
      void appApi.toast(friendlyMessage(e), "error");
    }
  }, [commitText]);
  const readTextKey = useCallback(() => void readText(), [readText]);

  const close = useCallback(() => {
    const s = sessionRef.current;
    if (s) void captureApi.cancel(s.gen);
  }, []);

  const reselect = useCallback(() => {
    if (live.current.busy) return;
    if (sessionRef.current?.mode === "editor") {
      setSel(live.current.layout.frame);
      return;
    }
    setSel(null);
    setPhase("idle");
    setToolState("pointer");
    setSelectedId(null);
  }, []);

  const selectAll = useCallback(() => {
    setSel(live.current.layout.bounds);
    setPhase("edit");
  }, []);

  // -------------------------------------------------------------- tools ----

  const setTool = useCallback(
    (t: Tool) => {
      if (live.current.textEdit) commitText();
      setToolState(t);
      if (t !== "pointer") setSelectedId(null);
    },
    [commitText],
  );
  const pickShape = useCallback(
    (s: ShapeKind) => {
      setShape(s);
      setTool("shapes");
    },
    [setTool],
  );

  const saveUi = useRef<number | undefined>(undefined);
  const persistUi = useCallback(
    (patch: { captureColor?: string; captureStroke?: number }) => {
      window.clearTimeout(saveUi.current);
      saveUi.current = window.setTimeout(() => void updateSettings({ uiState: patch }).catch(() => {}), 400);
    },
    [updateSettings],
  );
  const pickColor = useCallback(
    (c: string) => {
      setColor(c);
      persistUi({ captureColor: c });
      // Recolor the selected annotation, like most editors do. Only a real
      // change is an undo step: an empty one makes the next Ctrl+Z look dead.
      const { selectedId, anns } = live.current;
      const target = selectedId ? anns.find((a) => a.id === selectedId) : undefined;
      if (target && target.kind !== "blur" && target.color.toLowerCase() !== c.toLowerCase()) {
        commit(anns.map((a) => (a.id === selectedId && a.kind !== "blur" ? { ...a, color: c } : a)));
      }
    },
    [persistUi, commit],
  );
  const pickStroke = useCallback(
    (n: number) => {
      setStroke(n);
      persistUi({ captureStroke: n });
    },
    [persistUi],
  );

  // ------------------------------------------------------------ pointer ----

  const point = (e: { clientX: number; clientY: number }): Point => ({ x: e.clientX, y: e.clientY });

  const newAnn = (p: Point): Ann | null => {
    const { tool, shape, color, stroke } = live.current;
    const id = newId();
    switch (tool) {
      case "pen":
      case "highlighter":
        return { id, kind: tool, color, stroke, points: [p] };
      case "line":
      case "arrow":
        return { id, kind: tool, color, stroke, a: p, b: p };
      case "shapes":
        return { id, kind: shape, color, stroke, box: { x: p.x, y: p.y, w: 0, h: 0 } };
      case "blur":
        return { id, kind: "blur", box: { x: p.x, y: p.y, w: 0, h: 0 } };
      case "step":
        return { id, kind: "step", color, r: stepRadiusFor(stroke), at: p };
      default:
        return null;
    }
  };

  // Runs inside requestAnimationFrame, where React would schedule a normal
  // update and commit it after this frame was painted: the frame would trail
  // the cursor. flushSync commits before the paint (rAF caps it at one per
  // frame). "draw" paints the canvas directly.
  const apply = useCallback(() => {
    raf.current = 0;
    const d = drag.current;
    const pend = pending.current;
    if (!d || !pend) return;
    pending.current = { ...pend, pts: [] };
    const { p, shift } = pend;
    const { layout } = live.current;
    switch (d.kind) {
      case "new": {
        const q = shift ? squareFrom(d.start, p) : p;
        // A click wobbles a pixel or two: until the drag is real, stay idle
        // (the hovered window stays lit; pointerup handles the click).
        if (!d.prevSel && Math.abs(q.x - d.start.x) < MIN_SEL && Math.abs(q.y - d.start.y) < MIN_SEL) break;
        flushSync(() => {
          setSel(clampRect(normRect(d.start, q), layout.bounds));
          setPhase("selecting");
        });
        break;
      }
      case "move":
        flushSync(() => setSel(moveRect(d.orig, p.x - d.start.x, p.y - d.start.y, layout.bounds)));
        break;
      case "resize":
        flushSync(() => setSel(resizeRect(d.orig, d.handle, p, layout.bounds)));
        break;
      case "draw": {
        const a = d.ann;
        if (a.kind === "pen" || a.kind === "highlighter") {
          // Append in place: copying the whole stroke per frame is quadratic.
          for (const q of pend.pts.length ? pend.pts : [p]) a.points.push(q);
        } else if (a.kind === "line" || a.kind === "arrow") {
          d.ann = { ...a, b: shift ? snap45(a.a, p) : p };
        } else if (a.kind === "step") {
          // Placed where the button is released.
          d.ann = { ...a, at: p };
        } else if ("box" in a) {
          d.ann = { ...a, box: normRect(d.start, shift ? squareFrom(d.start, p) : p) };
        }
        redraw();
        break;
      }
      case "moveAnn": {
        const dx = p.x - d.start.x;
        const dy = p.y - d.start.y;
        if (!d.moved && Math.hypot(dx, dy) < 2) break;
        d.moved = true;
        const moved = translateAnn(d.orig, dx, dy);
        flushSync(() => setAnns(live.current.anns.map((a) => (a.id === moved.id ? moved : a))));
        break;
      }
      case "bar": {
        const pos = clampBar({ x: p.x - d.offset.x, y: p.y - d.offset.y }, d.size, viewportSize());
        flushSync(() => setFree((f) => ({ ...f, [d.which]: pos })));
        break;
      }
    }
  }, [redraw]);

  const queue = (e: ReactPointerEvent) => {
    const coalesced = typeof e.nativeEvent.getCoalescedEvents === "function" ? e.nativeEvent.getCoalescedEvents() : [];
    const prev = pending.current?.pts ?? [];
    pending.current = { p: point(e), shift: e.shiftKey, pts: [...prev, ...coalesced.map(point)] };
    if (!raf.current) raf.current = requestAnimationFrame(apply);
  };

  const updateCursor = (p: Point) => {
    const el = rootRef.current;
    if (!el) return;
    const { phase, tool, sel, anns, busy } = live.current;
    let cursor = "crosshair";
    // Reading the text: clicks on the canvas are ignored, say so.
    if (busy) cursor = "progress";
    else if (sessionRef.current?.mode === "video") cursor = "crosshair";
    else if (phase === "edit" && tool === "text") cursor = "text";
    else if (phase === "edit" && tool === "pointer" && sel) {
      const h = hitHandle(sel, p, HANDLE_HIT);
      if (h) cursor = CURSORS[h];
      else if (anns.some((a) => hitAnn(a, p, 4))) cursor = "move";
      else if (rectContains(sel, p)) cursor = "move";
    }
    if (el.style.cursor !== cursor) el.style.cursor = cursor;
  };

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    const s = sessionRef.current;
    if (!s || e.button !== 0 || live.current.busy) return;
    setOutsideTick((t) => t + 1);
    const p = point(e);
    const { phase, tool, sel, anns, layout, textEdit } = live.current;
    if (textEdit) {
      commitText();
      if (tool !== "text") return;
    }
    const capture = () => (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);

    if (s.mode === "video" || phase === "idle") {
      if (s.monitorCount > 1) void captureApi.claim(s.gen, monitorIndex).catch(() => {});
      if (s.mode !== "video" && !rectContains(layout.bounds, p)) return;
      drag.current = { kind: "new", start: p, prevSel: null, prevEdit: false };
      capture();
      return;
    }
    if (!sel) return;
    if (tool === "pointer") {
      const h = hitHandle(sel, p, HANDLE_HIT);
      if (h) {
        drag.current = { kind: "resize", handle: h, orig: sel };
      } else {
        const hit = [...anns].reverse().find((a) => hitAnn(a, p, 4));
        if (hit) {
          setSelectedId(hit.id);
          drag.current = { kind: "moveAnn", start: p, orig: hit, moved: false };
        } else if (rectContains(sel, p)) {
          setSelectedId(null);
          drag.current = { kind: "move", start: p, orig: sel };
        } else if (s.mode === "image") {
          // Outside the frame: start a new selection (annotations stay put).
          setSelectedId(null);
          if (s.monitorCount > 1) void captureApi.claim(s.gen, monitorIndex).catch(() => {});
          drag.current = { kind: "new", start: p, prevSel: sel, prevEdit: phase === "edit" };
          setPhase("selecting");
        } else {
          setSelectedId(null);
          return;
        }
      }
      capture();
      return;
    }
    // Drawing tools: the frame stays fixed.
    if (tool === "text") {
      e.preventDefault();
      setTextEdit({ at: { x: p.x, y: p.y - textSizeFor(live.current.stroke) * TEXT_LINE * 0.5 }, text: "", replace: null });
      return;
    }
    const a = newAnn(p);
    if (!a) return;
    drag.current = { kind: "draw", ann: a, start: p };
    pending.current = { p, shift: e.shiftKey, pts: [] };
    capture();
    redraw();
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (drag.current) return queue(e);
    const p = point(e);
    updateCursor(p);
    const { wins, phase } = live.current;
    if (wins.length && phase === "idle") {
      const w = windowAt(wins, p);
      setHoverWin((cur) => (cur === w ? cur : w));
    }
  };

  const onPointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    if (raf.current) {
      cancelAnimationFrame(raf.current);
      raf.current = 0;
    }
    if (pending.current) apply();
    drag.current = null;
    pending.current = null;
    const s = sessionRef.current;
    if (!s) return;
    const p = point(e);
    switch (d.kind) {
      case "new": {
        const r = clampRect(normRect(d.start, e.shiftKey ? squareFrom(d.start, p) : p), live.current.layout.bounds);
        const tiny = r.w < MIN_SEL || r.h < MIN_SEL;
        if (s.mode === "video") {
          const dpr = window.devicePixelRatio || 1;
          if (tiny) void captureApi.pickVideo(s.gen, monitorIndex, null, true).catch(reportError);
          else void captureApi.pickVideo(s.gen, monitorIndex, toImagePx(r, { x: 0, y: 0, w: 0, h: 0 }, dpr), false).catch(reportError);
          return;
        }
        // Window detection: a click (no drag) from scratch takes the window under it.
        const win = tiny && !d.prevSel && s.mode === "image" ? windowAt(live.current.wins, p) : null;
        if (tiny && !win) {
          setSel(null);
          setPhase("idle");
          return;
        }
        const picked = win ? clampRect(win, live.current.layout.bounds) : r;
        setHoverWin(null);
        setSel(picked);
        setPhase("edit");
        if (s.mode === "image" && live.current.settings.capture.copyOnRelease) {
          live.current.sel = picked;
          void finish("copy");
        }
        break;
      }
      case "draw":
        if (meaningful(d.ann)) commit([...live.current.anns, d.ann]);
        else redraw();
        break;
      case "moveAnn":
        if (d.moved) {
          const moved = translateAnn(d.orig, p.x - d.start.x, p.y - d.start.y);
          commit(history.current.present.map((a) => (a.id === moved.id ? moved : a)));
        }
        break;
      default:
        break;
    }
    updateCursor(p);
  };

  const onDoubleClick = (e: ReactMouseEvent) => {
    const { tool, anns } = live.current;
    if (tool !== "pointer") return;
    const p = point(e);
    const hit = [...anns].reverse().find((a) => a.kind === "text" && hitAnn(a, p, 4));
    if (hit && hit.kind === "text") setTextEdit({ at: hit.at, text: hit.text, replace: hit });
  };

  const reportError = (e: unknown) => {
    void captureApi.pageError("rpc", describeError(e)).catch(() => {});
    void appApi.toast(friendlyMessage(e), "error");
  };

  // Bar callbacks stay stable so the memoized bars skip the per-frame renders
  // of a drag (only the .cap-dock wrapper moves).
  const barGrip = useCallback((which: "tools" | "actions", e: ReactPointerEvent) => {
    e.stopPropagation();
    if (e.button !== 0) return;
    const el = (which === "tools" ? toolsRef : actionsRef).current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    drag.current = { kind: "bar", which, offset: { x: e.clientX - r.left, y: e.clientY - r.top }, size: { w: r.width, h: r.height } };
    const root = rootRef.current;
    if (!root) return;
    root.setPointerCapture(e.pointerId);
    // The root captures the drag, so its cursor is the one shown: a closed
    // hand while the bar is carried (pointerup puts the usual one back).
    root.style.cursor = "grabbing";
  }, []);
  const gripTools = useCallback((e: ReactPointerEvent) => barGrip("tools", e), [barGrip]);
  const gripActions = useCallback((e: ReactPointerEvent) => barGrip("actions", e), [barGrip]);
  const returnTools = useCallback(() => setFree((f) => ({ ...f, tools: null })), []);
  const returnActions = useCallback(() => setFree((f) => ({ ...f, actions: null })), []);
  const copy = useCallback(() => void finish("copy"), [finish]);
  const save = useCallback(() => void finish("save"), [finish]);
  const print = useCallback(() => void finish("print"), [finish]);

  // ----------------------------------------------------------- keyboard ----

  const onKey = useRef<(e: KeyboardEvent) => void>(() => {});
  onKey.current = (e: KeyboardEvent) => {
    const s = sessionRef.current;
    if (!s) return;
    const { phase, tool, sel, textEdit, busy, reading } = live.current;
    if (textEdit) return;
    if (busy) {
      // Reading the text can take a while: Escape cancels it (the late
      // result is dropped on both sides).
      if (reading && e.key === "Escape") {
        e.preventDefault();
        close();
      }
      return;
    }
    const k = e.key.toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    const tKey = performance.now();

    if (e.key === "Escape") {
      e.preventDefault();
      if (drag.current) {
        // Cancel the drag and put back what it had already changed (C8).
        const plan = cancelPlan(drag.current);
        drag.current = null;
        pending.current = null;
        if (raf.current) {
          cancelAnimationFrame(raf.current);
          raf.current = 0;
        }
        if (plan.sel !== undefined) setSel(plan.sel);
        if (plan.phase) setPhase(plan.phase);
        const restored = plan.ann;
        if (restored) setAnns(live.current.anns.map((a) => (a.id === restored.id ? restored : a)));
        redraw();
        return;
      }
      // With a drawing tool, the first Escape drops the tool.
      if (tool !== "pointer" && phase === "edit") {
        setTool("pointer");
        return;
      }
      close();
      return;
    }
    if (s.mode === "video") {
      if (e.key === "Enter") void captureApi.pickVideo(s.gen, monitorIndex, null, true).catch(reportError);
      return;
    }
    if (ctrl && !e.altKey) {
      if (k === "c" && sel) return e.preventDefault(), void finish("copy", tKey);
      if (k === "s" && sel) return e.preventDefault(), void finish("save", tKey);
      if (k === "p" && sel) return e.preventDefault(), void finish("print", tKey);
      if (k === "a") return e.preventDefault(), selectAll();
      if (k === "z" && !e.shiftKey) return e.preventDefault(), undo();
      if (k === "y" || (k === "z" && e.shiftKey)) return e.preventDefault(), redo();
      return;
    }
    if (phase !== "edit" || e.altKey) return;
    if (e.key === "Delete" || e.key === "Backspace") return e.preventDefault(), deleteSelected();
    const def = [...TOOLS, ...TOOLS_AFTER, ...(live.current.settings.capture.stepTool ? [STEP_TOOL] : [])].find((t) => t.key.toLowerCase() === k);
    if (def) return e.preventDefault(), setTool(def.id);
    const sh = SHAPES.find((x) => x.key?.toLowerCase() === k);
    if (sh) return e.preventDefault(), pickShape(sh.id);
  };
  useEffect(() => {
    const h = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);

  // Turned off in Settings while in use: back to the pointer.
  useEffect(() => {
    if (!stepOn && tool === "step") setTool("pointer");
  }, [stepOn, tool, setTool]);

  // ------------------------------------------------------------ toolbars ----

  // While reading the text the bars stay (marked busy): unmounting them would
  // drop the keyboard focus and replay their entrance on an empty result.
  const showBars = !!session && session.mode !== "video" && phase === "edit" && !!sel && (!busy || reading);
  // A moved bar shows an extra "Devolver a su lugar" key: re-measure on both changes.
  const toolsMoved = !!free.tools;
  const actionsMoved = !!free.actions;

  useLayoutEffect(() => {
    if (!showBars) return;
    const t = toolsRef.current;
    const a = actionsRef.current;
    if (!t || !a) return;
    const next = { tools: { w: t.offsetWidth, h: t.offsetHeight }, actions: { w: a.offsetWidth, h: a.offsetHeight } };
    setBarSizes((cur) =>
      cur.tools.w === next.tools.w && cur.tools.h === next.tools.h && cur.actions.w === next.actions.w && cur.actions.h === next.actions.h
        ? cur
        : next,
    );
  }, [showBars, orientation, collapsed, tool, phase, selectedId, canUndo, canRedo, session, toolsMoved, actionsMoved, stepOn, ocrOn]);

  const measured = barSizes.tools.w > 0 && barSizes.actions.w > 0;
  const dock = showBars && sel && measured ? dockToolbars(sel, viewport, barSizes, { toolsOrientation: orientation }) : null;
  const toolsPos = free.tools ? clampBar(free.tools, barSizes.tools, viewport) : dock?.tools;
  const actionsPos = free.actions ? clampBar(free.actions, barSizes.actions, viewport) : dock?.actions;
  const toolsTip: TipSide =
    orientation === "vertical" ? ((toolsPos?.x ?? 0) > viewport.w / 2 ? "left" : "right") : (toolsPos?.y ?? 0) > viewport.h / 2 ? "top" : "bottom";
  const actionsTip: TipSide = (actionsPos?.y ?? 0) > viewport.h / 2 ? "top" : "bottom";
  const toolsTipAlign = orientation === "horizontal" ? tipAlign(toolsPos, barSizes.tools, viewport) : undefined;
  const actionsTipAlign = tipAlign(actionsPos, barSizes.actions, viewport);

  const toggleOrientation = useCallback(() => {
    const next = orientation === "vertical" ? "horizontal" : "vertical";
    setFree((f) => ({ ...f, tools: null }));
    void updateSettings({ uiState: { captureToolbarOrientation: next } }).catch(() => {});
  }, [orientation, updateSettings]);
  const toggleCollapse = useCallback(() => {
    setCollapsed((c) => {
      saveCollapsed(!c);
      return !c;
    });
  }, []);

  // ------------------------------------------------------------- render ----

  /** Light the edge of the screen a click would record, on that screen. */
  const aimAt = (monitor: number | null) => {
    if (!session || session.monitorCount < 2) return;
    setAim(monitor);
    void captureApi.aim(session.gen, monitor).catch(() => {});
  };

  const visible = !!session && (session.mode === "video" || imgReady);
  const scrim = mode === "editor" ? "var(--cap-scrim-strong)" : mode === "video" ? "var(--cap-scrim-light)" : "var(--cap-scrim)";
  const sizeText = sel ? sizeLabel(sel, layout.frame, layout.scale) : "";
  const labelPos = sel ? sizeLabelPos(sel, { w: sizeText.length * 7.2 + 14, h: 22 }, viewport) : null;
  const handles = sel && phase === "edit" && !drawing && mode !== "video" ? handlePoints(sel) : null;
  const textSize = textEdit?.replace?.kind === "text" ? textEdit.replace.size : textSizeFor(stroke);
  const textColor = textEdit?.replace?.kind === "text" ? textEdit.replace.color : color;

  return (
    <div
      ref={rootRef}
      className={`cap-root ${visible ? "is-visible" : ""} ${reading ? "is-reading" : ""} cap-mode-${mode}`}
      style={{ ["--cap-sel" as string]: selectionColor, ["--cap-dim" as string]: scrim }}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onDoubleClick={onDoubleClick}
      onPointerEnter={() => setVideoHover(true)}
      onPointerLeave={() => {
        setVideoHover(false);
        setHoverWin(null);
      }}
    >
      <img
        ref={imgRef}
        className="cap-frame"
        alt=""
        draggable={false}
        crossOrigin="anonymous"
        decoding="async"
        style={{ left: layout.frame.x, top: layout.frame.y, width: layout.frame.w, height: layout.frame.h }}
      />

      {visible && (
        <>
          {sel ? (
            <div className="cap-dim" style={{ transform: `translate(${sel.x}px, ${sel.y}px)`, width: sel.w, height: sel.h }} />
          ) : hoverWin && phase === "idle" ? (
            <div className="cap-win" style={{ transform: `translate(${hoverWin.x}px, ${hoverWin.y}px)`, width: hoverWin.w, height: hoverWin.h }} />
          ) : (
            <div className={`cap-dim-full ${mode !== "video" ? "" : aim === monitorIndex ? "cap-aim" : aim === null && videoHover ? "is-hover" : ""}`} />
          )}
        </>
      )}

      <canvas ref={canvasRef} className="cap-canvas" style={{ width: viewport.w, height: viewport.h }} />

      {visible && sel && (
        <div className="cap-sel" style={{ transform: `translate(${sel.x}px, ${sel.y}px)`, width: sel.w, height: sel.h }}>
          {handles &&
            HANDLES.filter((h) => (h === "n" || h === "s" ? sel.w >= 36 : h === "e" || h === "w" ? sel.h >= 36 : true)).map((h) => (
              <span key={h} className="cap-handle" style={{ transform: `translate(${handles[h].x - sel.x}px, ${handles[h].y - sel.y}px)` }} />
            ))}
        </div>
      )}
      {visible && sel && labelPos && mode !== "editor" && (
        <div className="cap-size" style={{ transform: `translate(${labelPos.x}px, ${labelPos.y}px)` }}>
          {sizeText}
        </div>
      )}

      {visible && mode === "image" && phase === "idle" && session?.focused && (
        <div className="cap-hint" role="status">
          {wins.length ? "Hacé clic en una ventana o arrastrá un área" : "Arrastrá para elegir un área"} <span className="cap-hint-sep">·</span>{" "}
          <kbd>Ctrl</kbd>+<kbd>A</kbd> pantalla completa{" "}
          <span className="cap-hint-sep">·</span> <kbd>Esc</kbd> salir
        </div>
      )}
      {visible && mode === "editor" && session?.sourceName && !reading && <div className="cap-hint cap-hint--editor">{session.sourceName}</div>}
      {visible && reading && (
        <div className="cap-hint" role="status">
          Leyendo el texto… <span className="cap-hint-sep">·</span> <kbd>Esc</kbd> cancelar
        </div>
      )}

      {/* Video: dragging an area is the default; this panel adds "record a whole monitor". */}
      {visible && mode === "video" && session && !drag.current && phase === "idle" && !sel && (
        <div className="cap-monitors" onPointerDown={(e) => e.stopPropagation()} onPointerUp={(e) => e.stopPropagation()}>
          <div className="cap-monitors__title">Grabar una pantalla completa</div>
          <div className="cap-monitors__list" onPointerLeave={() => aimAt(null)}>
            {screenChoices(
              session.monitors?.length ? session.monitors : [{ index: monitorIndex, name: session.monitorName, primary: session.primary, x: 0, y: 0, width: 16, height: 9 }],
              monitorIndex,
            ).map((m) => (
              <button
                key={m.index}
                type="button"
                className={`cap-monitor ${m.index === monitorIndex ? "is-here" : ""}`}
                title={m.name}
                onPointerEnter={() => aimAt(m.index)}
                onFocus={() => aimAt(m.index)}
                onBlur={() => aimAt(null)}
                onClick={() => void captureApi.pickVideo(session.gen, m.index, null, true).catch(reportError)}
              >
                <span
                  className="cap-monitor__screen"
                  style={{
                    aspectRatio: `${Math.max(1, m.width)} / ${Math.max(1, m.height)}`,
                    // max-height alone does not narrow a full-width box: a portrait
                    // screen would stay wide. Cap the width so the height fits the row.
                    maxWidth: (MONITOR_SCREEN_H * Math.max(1, m.width)) / Math.max(1, m.height),
                  }}
                >
                  <span className="cap-monitor__mark" aria-hidden>
                    {m.side ? SIDE_ICONS[m.side] : <MousePointer2 size={22} />}
                  </span>
                </span>
                <span className="cap-monitor__stand" aria-hidden />
                <span className="cap-monitor__name">
                  {m.label}
                  {m.side && <small>{SIDE_TEXT[m.side]}</small>}
                  {m.primary && session.monitorCount > 1 && <small>principal</small>}
                </span>
              </button>
            ))}
          </div>
          <div className="cap-monitors__foot">
            o arrastrá para marcar un área <span className="cap-hint-sep">·</span> <kbd>Esc</kbd> salir
          </div>
        </div>
      )}

      {textEdit && (
        <textarea
          ref={textRef}
          className="cap-text"
          defaultValue={textEdit.text}
          spellCheck={false}
          placeholder="Escribí…"
          style={{
            // .cap-text has 2px of side padding (keeps the caret off the
            // outline); the canvas draws the glyphs at at.x.
            transform: `translate(${textEdit.at.x - 2}px, ${textEdit.at.y}px)`,
            font: textFont(textSize),
            lineHeight: TEXT_LINE,
            color: textColor,
          }}
          onPointerDown={(e) => e.stopPropagation()}
          onBlur={commitText}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Escape") {
              e.preventDefault();
              setTextEdit(null);
            } else if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              commitText();
            }
          }}
        />
      )}

      {showBars && (
        <>
          <div
            ref={toolsRef}
            className={`cap-dock ${toolsPos ? "is-placed" : ""}`}
            // Which side of the selection the bar sits on: it enters from there.
            data-dock={free.tools ? undefined : dock?.tools.side}
            style={toolsPos ? { transform: `translate(${toolsPos.x}px, ${toolsPos.y}px)` } : undefined}
            onPointerDown={(e) => e.stopPropagation()}
          >
            <ToolsBar
              orientation={orientation}
              collapsed={collapsed}
              tool={tool}
              shape={shape}
              color={color}
              stroke={stroke}
              canUndo={canUndo}
              canRedo={canRedo}
              canDelete={!!selectedId}
              canClear={anns.length > 0}
              stepTool={stepOn}
              moved={toolsMoved}
              tipSide={toolsTip}
              tipAlign={toolsTipAlign}
              popSide={toolsTip}
              outsideTick={outsideTick}
              onTool={setTool}
              onShape={pickShape}
              onColor={pickColor}
              onStroke={pickStroke}
              onUndo={undo}
              onRedo={redo}
              onDelete={deleteSelected}
              onClear={clearAll}
              onGripDown={gripTools}
              onToggleCollapse={toggleCollapse}
              onToggleOrientation={toggleOrientation}
              onReturn={returnTools}
            />
          </div>
          <div
            ref={actionsRef}
            className={`cap-dock ${actionsPos ? "is-placed" : ""}`}
            data-dock={free.actions ? undefined : dock?.actions.side}
            style={actionsPos ? { transform: `translate(${actionsPos.x}px, ${actionsPos.y}px)` } : undefined}
            onPointerDown={(e) => e.stopPropagation()}
          >
            <ActionsBar
              moved={actionsMoved}
              busy={busy}
              tipSide={actionsTip}
              tipAlign={actionsTipAlign}
              onCopy={copy}
              onSave={save}
              onPrint={print}
              onReadText={ocrOn ? readTextKey : undefined}
              onReselect={reselect}
              onClose={close}
              onGripDown={gripActions}
              onReturn={returnActions}
            />
          </div>
        </>
      )}
    </div>
  );
}
