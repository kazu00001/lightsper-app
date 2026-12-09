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
 * jump. While capturing, an invisible copy with every tag on reserves the
 * widest size up front; the visible pill then grows and shrinks inside that
 * space with a CSS transition, and the window never resizes. */
export function Timer({ phase, face, elapsedMs, muted, onDiscard }: Props) {
  const capturing = phase === "recording" || phase === "paused";
  const clock = (paused: boolean, isMuted: boolean) => (
    <>
      <i className="dw-timer__dot" />
      <span className="dw-timer__time">{formatDuration(elapsedMs)}</span>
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
      {capturing && (
        <div className="dw-timer dw-timer--ghost" aria-hidden="true">
          {clock(true, true)}
          {discard}
        </div>
      )}
      {/* The X stays while the pill fades out (done, error, idle) so its width
          doesn't snap; the faded pill takes no pointer events. */}
      <div className="dw-timer" data-phase={phase} data-face={face}>
        {face === "transcribing" ? <span>Transcribiendo…</span> : clock(phase === "paused", muted && capturing)}
        {discard}
      </div>
    </div>
  );
}
