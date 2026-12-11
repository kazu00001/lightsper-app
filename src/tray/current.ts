// "Corriente" (approved tray P3): one turquoise light that keeps circling the
// dictation key. It never restarts: switching between dictating and
// transcribing only eases its speed, tail and brightness (attack ~90 ms,
// release ~500 ms), so the light never jumps.

export type CurrentMode = "off" | "voice" | "busy";

/** Target look per mode: alpha 0..1, tail as a fraction of a lap, speed in degrees per second. */
export const CURRENT_TARGET: Record<CurrentMode, { alpha: number; tail: number; speed: number }> = {
  off: { alpha: 0, tail: 0.15, speed: 90 },
  voice: { alpha: 0.7, tail: 0.22, speed: 110 },
  busy: { alpha: 0.95, tail: 0.46, speed: 330 },
};

export interface CurrentState {
  angle: number;
  alpha: number;
  tail: number;
  speed: number;
}

export const CURRENT_REST: CurrentState = { angle: 0, alpha: 0, tail: 0.15, speed: 90 };

/** One frame: ease toward the mode's target, then move the light on. */
export function stepCurrent(s: CurrentState, mode: CurrentMode, dt: number): CurrentState {
  const t = CURRENT_TARGET[mode];
  const ease = (from: number, to: number) => from + (to - from) * Math.min(1, dt / (to > from ? 90 : 500));
  const speed = ease(s.speed, t.speed);
  return {
    angle: (s.angle + (speed * dt) / 1000) % 360,
    alpha: ease(s.alpha, t.alpha),
    tail: ease(s.tail, t.tail),
    speed,
  };
}
