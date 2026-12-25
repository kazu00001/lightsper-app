import { describe, expect, it } from "vitest";
import { deliveryNote, timerFace, elapsedNow, errorActions, folderColor, MODEL_COLORS, preview, showDoneBubble, showErrorBubble, soundFor, toVisual, isUndoDiscard, retryLabel, folderVisual, exitPose, keepsBubble, retentionNotice, retentionEmptyHint } from "./logic";

describe("folderColor", () => {
  it("uses the model's original color when none is set or it is invalid", () => {
    expect(folderColor("realistic", null)).toBe(MODEL_COLORS.realistic);
    expect(folderColor("metallic", "red")).toBe(MODEL_COLORS.metallic);
  });
  it("uses a valid user HEX", () => {
    expect(folderColor("metallic", "#12AbEf")).toBe("#12AbEf");
  });
});

describe("phases", () => {
  it("maps recording to the listening visual", () => {
    expect(toVisual("recording")).toBe("listening");
    expect(toVisual("transcribing")).toBe("transcribing");
  });

  it("plays start only when capture begins and stop only when it ends", () => {
    expect(soundFor("idle", "recording")).toBe("start");
    expect(soundFor("done", "recording")).toBe("start");
    expect(soundFor("paused", "recording")).toBeNull();
    expect(soundFor("recording", "paused")).toBeNull();
    expect(soundFor("recording", "transcribing")).toBe("stop");
    expect(soundFor("paused", "transcribing")).toBe("stop");
    expect(soundFor("error", "transcribing")).toBeNull(); // retry from the bubble
    expect(soundFor("recording", "idle")).toBeNull(); // cancel
  });
});

describe("elapsedNow", () => {
  it("advances only while recording", () => {
    expect(elapsedNow({ phase: "recording", elapsedMs: 1000 }, 5000, 5600)).toBe(1600);
    expect(elapsedNow({ phase: "paused", elapsedMs: 1000 }, 5000, 9000)).toBe(1000);
    expect(elapsedNow({ phase: "recording", elapsedMs: 1000 }, 5000, 4000)).toBe(1000);
  });
});

describe("error bubble", () => {
  it("offers retry for transient errors and settings for setup errors", () => {
    expect(errorActions("offline")).toEqual({ retry: true, settings: false });
    // A bad key: fix it, then retry the same audio.
    expect(errorActions("groq_key_missing")).toEqual({ retry: false, settings: true });
    expect(errorActions("groq_key_invalid")).toEqual({ retry: true, settings: true });
    expect(errorActions("mic_unavailable")).toEqual({ retry: false, settings: true });
    expect(errorActions("no_speech")).toEqual({ retry: false, settings: false });
    expect(errorActions("local_model_missing")).toEqual({ retry: false, settings: true });
    expect(errorActions(undefined)).toEqual({ retry: false, settings: false });
  });
});

describe("texts", () => {
  it("describes the delivery", () => {
    expect(deliveryNote("pasted")).toMatch(/Pegado/);
    expect(deliveryNote("copied")).toMatch(/Ctrl\+V/);
    expect(deliveryNote(null)).toBe("Listo");
    expect(deliveryNote("none")).toBe("Listo");
  });
  it("keeps the old wording when a delivery has no note", () => {
    expect(deliveryNote("pasted", null)).toBe("Pegado donde estabas");
    expect(deliveryNote("copied", null)).toBe("Copiado: pegalo con Ctrl+V");
    expect(deliveryNote("copied", undefined)).toBe("Copiado: pegalo con Ctrl+V");
  });
  it("says why the text was only copied when the window is an administrator's", () => {
    expect(deliveryNote("copied", "admin")).toBe("Esa ventana es de administrador. Copiado: pegalo con Ctrl+V");
  });
  it("ignores a note on a delivery that was not a copy", () => {
    expect(deliveryNote("pasted", "admin")).toBe("Pegado donde estabas");
    expect(deliveryNote("none", "admin")).toBe("Listo");
  });
  it("previews long text on one line", () => {
    expect(preview("hola\n  mundo")).toBe("hola mundo");
    const p = preview("a".repeat(100), 10);
    expect(p.length).toBe(10);
    expect(p.endsWith("…")).toBe(true);
    expect(preview(null)).toBe("");
  });
});

describe("showDoneBubble", () => {
  it("shows nothing once the text was pasted where the user was", () => {
    expect(showDoneBubble("pasted")).toBe(false);
  });
  it("waits for the delivery result before showing anything", () => {
    expect(showDoneBubble(null)).toBe(false);
  });
  it("still shows the bubble when the text was only copied or not delivered", () => {
    expect(showDoneBubble("copied")).toBe(true);
    expect(showDoneBubble("none")).toBe(true);
  });
});

describe("showErrorBubble", () => {
  it("stays silent when nothing was heard", () => {
    expect(showErrorBubble("no_speech")).toBe(false);
  });
  it("explains that the local model is still downloading, with no Settings button", () => {
    expect(showErrorBubble("local_model_downloading")).toBe(true);
    expect(errorActions("local_model_downloading")).toEqual({ retry: false, settings: false });
  });
  it("still explains real failures", () => {
    expect(showErrorBubble("offline")).toBe(true);
    expect(showErrorBubble("groq_key_missing")).toBe(true);
    expect(showErrorBubble(undefined)).toBe(true);
  });
});

describe("timerFace", () => {
  it("keeps saying transcribing while the timer fades out after a transcription", () => {
    expect(timerFace("transcribing", "recording")).toBe("transcribing");
    expect(timerFace("done", "transcribing")).toBe("transcribing");
    expect(timerFace("error", "transcribing")).toBe("transcribing");
    expect(timerFace("idle", "transcribing")).toBe("transcribing");
  });

  it("shows the clock while capturing, or when the session ended without transcribing", () => {
    expect(timerFace("recording", "transcribing")).toBe("clock");
    expect(timerFace("paused", "recording")).toBe("clock");
    expect(timerFace("error", "recording")).toBe("clock");
    expect(timerFace("idle", "idle")).toBe("clock");
  });
});

describe("discarded recordings (undo)", () => {
  it("recognizes the kept-audio bubble and labels its button 'Deshacer'", () => {
    expect(isUndoDiscard("discarded")).toBe(true);
    expect(isUndoDiscard("offline")).toBe(false);
    expect(isUndoDiscard(undefined)).toBe(false);
    expect(retryLabel("discarded")).toBe("Deshacer");
    expect(retryLabel("offline")).toBe("Reintentar");
  });
  it("keeps the old error actions unchanged", () => {
    expect(errorActions("discarded")).toEqual({ retry: false, settings: false });
  });
  it("leaves the folder calm: a discard on purpose is not a failure", () => {
    expect(folderVisual("error", "discarded")).toBe("idle");
    expect(folderVisual("error", "offline")).toBe("error");
    expect(folderVisual("recording", undefined)).toBe("listening");
  });
  it("closes the folder calmly when nothing was heard: no red lamp, no shake", () => {
    expect(folderVisual("error", "no_speech")).toBe("idle");
    expect(folderVisual("error", undefined)).toBe("error");
    expect(folderVisual("transcribing", "no_speech")).toBe("transcribing");
  });
});

describe("exitPose", () => {
  it("holds the last pose while the window fades out", () => {
    expect(exitPose("idle", "idle", "done", true)).toBe("done");
    expect(exitPose("idle", "idle", "transcribing", true)).toBe("transcribing");
  });
  it("rests once the fade is over, and never holds a pose during a session", () => {
    expect(exitPose("idle", "idle", "done", false)).toBe("idle");
    expect(exitPose("recording", "listening", "done", true)).toBe("listening");
    expect(exitPose("error", "idle", "listening", true)).toBe("idle"); // a discard stays calm
  });
});

describe("keepsBubble", () => {
  it("keeps it for a result and for errors that explain themselves", () => {
    expect(keepsBubble("done", undefined)).toBe(true);
    expect(keepsBubble("error", "offline")).toBe(true);
    expect(keepsBubble("error", "discarded")).toBe(true);
  });
  it("lets it fade out when the session moves on or closes", () => {
    expect(keepsBubble("transcribing", undefined)).toBe(false); // Reintentar / Deshacer
    expect(keepsBubble("recording", undefined)).toBe(false);
    expect(keepsBubble("idle", "offline")).toBe(false);
    expect(keepsBubble("error", "no_speech")).toBe(false);
  });
});

describe("transcript retention texts", () => {
  it("keeps the original 48-hour wording by default", () => {
    expect(retentionNotice("48h")).toBe("Las sesiones de audio y las transcripciones se borran solas a las 48 horas.");
    expect(retentionEmptyHint("48h")).toBe("Lo que dictes aparece acá durante 48 horas.");
  });

  it("says transcripts stay longer while audio still goes after 48 hours", () => {
    expect(retentionNotice("7d")).toBe("Las sesiones de audio se borran solas a las 48 horas; las transcripciones, a los 7 días.");
    expect(retentionNotice("30d")).toContain("a los 30 días");
    expect(retentionNotice("never")).toBe("Las sesiones de audio se borran solas a las 48 horas; las transcripciones quedan hasta que las borres.");
    expect(retentionEmptyHint("7d")).toBe("Lo que dictes aparece acá durante 7 días.");
    expect(retentionEmptyHint("never")).toBe("Lo que dictes queda guardado acá.");
  });
});
