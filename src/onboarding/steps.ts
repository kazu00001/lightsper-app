// Onboarding flow (S5, L1 section 3): a language screen, then the 7 steps,
// plus the permissions screen on macOS.

export type StepId = "permissions" | "engine" | "voice" | "hotkey" | "paste" | "autostart" | "privacy" | "done";

export interface Flow {
  steps: StepId[];
  /** -1 = language/welcome screen. */
  index: number;
  /** Furthest step reached (goto may only jump back to visited steps). */
  visited: number;
  /** Direction of the last move, for the slide transition. */
  dir: 1 | -1;
}

export interface FlowContext {
  /** The engine chosen on the engine step. */
  engine: "groq" | "local";
  groqReady: boolean;
  /** The local model is installed or downloading (it can finish in the background). */
  localReady: boolean;
  /** "Configurar después" on the engine step. */
  groqSkipped: boolean;
  /** The dictation hotkey is not empty. Omitted = not checked. */
  dictationHotkeySet?: boolean;
}

export type FlowAction = { type: "next" } | { type: "back" } | { type: "goto"; index: number };

const BASE: StepId[] = ["engine", "voice", "hotkey", "paste", "autostart", "privacy", "done"];

export function buildSteps(platform: string): StepId[] {
  return platform === "macos" ? ["permissions", ...BASE] : [...BASE];
}

export function initialFlow(steps: StepId[]): Flow {
  return { steps, index: -1, visited: -1, dir: 1 };
}

/** Whether "Siguiente" is allowed on this step. The last step finishes instead. */
export function canAdvance(step: StepId, ctx: FlowContext): boolean {
  if (step === "engine") return ctx.groqSkipped || (ctx.engine === "local" ? ctx.localReady : ctx.groqReady);
  if (step === "hotkey") return ctx.dictationHotkeySet !== false;
  return step !== "done";
}

export function flowReduce(f: Flow, a: FlowAction, ctx: FlowContext): Flow {
  switch (a.type) {
    case "next": {
      if (f.index >= f.steps.length - 1) return f;
      if (f.index >= 0 && !canAdvance(f.steps[f.index], ctx)) return f;
      const index = f.index + 1;
      return { ...f, index, visited: Math.max(f.visited, index), dir: 1 };
    }
    case "back":
      return f.index < 0 ? f : { ...f, index: f.index - 1, dir: -1 };
    case "goto":
      if (a.index < -1 || a.index > f.visited || a.index === f.index) return f;
      return { ...f, index: a.index, dir: a.index > f.index ? 1 : -1 };
  }
}

/** 0..1 for the progress bar. */
export function progress(f: Flow): number {
  return f.index < 0 ? 0 : (f.index + 1) / f.steps.length;
}
