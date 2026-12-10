import { X } from "lucide-react";
import type { DictationPhase } from "../shared/types";
import { formatDuration } from "../shared/ui";

interface Props {
  phase: DictationPhase;
  face: "clock" | "transcribing";
  elapsedMs: number;
  muted: boolean;
  onDiscard: () => void;
}

/** Clock pill under the folder, with its "En pausa" / "Silenciado" tags.
 *
 * The bubble window is sized to its content and re-anchored whenever that size
 * changes, so a tag that pops in by growing the content makes the whole bubble
 * jump. An invisible copy with every tag on reserves the widest size up front;
 * the visible pill then grows and shrinks inside that space with a CSS
 * transition, and the window never resizes.
 *
 * The reserve stays at idle (the hidden window already has the capture size
 * when the hotkey shows it) and while transcribing (the control keys don't
 * slide as they retract). It goes at done and error: the transparent window
 * would otherwise stay wider and block clicks under it while the bubble is up. */
export function Timer({ phase, face, elapsedMs, muted, onDiscard }: Props) {
  const capturing = phase === "recording" || phase === "paused";
  const reserve = phase !== "done" && phase !== "error";
  const clock = (ms: number, paused: boolean, isMuted: boolean) => (
    <>
      <i className="dw-timer__dot" />
      <span className="dw-timer__time">{formatDuration(ms)}</span>
      <span className="dw-timer__tag" data-on={paused}>
        En pausa
      </span>
      <span className="dw-timer__tag" data-on={isMuted}>
        Silenciado
      </span>
    </>
  );
  const discard = (
    <button type="button" className="dw-x dw-x--s" aria-label="Descartar" title="Descartar" tabIndex={-1} onClick={onDiscard}>
      <X size={11} />
    </button>
  );

  return (
    <div className="dw-timer-cell">
      {reserve && (
        <div className="dw-timer dw-timer--ghost" aria-hidden="true">
          {/* At idle it matches the "0:00" a new recording starts with. */}
          <span className="dw-timer__face">{clock(phase === "idle" ? 0 : elapsedMs, true, true)}</span>
          {discard}
        </div>
      )}
      {/* The X stays while the pill fades out (done, error, idle) so its width
          doesn't snap; the faded pill takes no pointer events. */}
      {/* The face is keyed: going from the clock to "Transcribiendo…" (and
          back at the next recording) rises the new one in instead of
          swapping the text in place. */}
      <div className="dw-timer" data-phase={phase} data-face={face}>
        <span className="dw-timer__face" key={face}>
          {face === "transcribing" ? <span>Transcribiendo…</span> : clock(elapsedMs, phase === "paused", muted && capturing)}
        </span>
        {discard}
      </div>
    </div>
  );
}
