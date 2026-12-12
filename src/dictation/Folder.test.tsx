import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { FolderModel } from "../shared/types";
import { Folder, type FolderVisualState } from "./Folder";

const MODELS: FolderModel[] = ["animated", "metallic", "realistic", "pill", "edge", "glass", "line", "bellows", "grille"];
const STATES: FolderVisualState[] = ["idle", "listening", "paused", "transcribing", "done", "error"];

describe("Folder", () => {
  it("renders every model in every state with its state attribute", () => {
    for (const model of MODELS) {
      for (const state of STATES) {
        const html = renderToStaticMarkup(<Folder model={model} color={null} scale={1} motion="wave" state={state} level={0.5} />);
        expect(html).toContain(`data-state="${state}"`);
        expect(html).toContain(`ctf--${model}`);
      }
    }
  });

  it("uses the level only while listening", () => {
    const on = renderToStaticMarkup(<Folder model="animated" color={null} scale={1} motion="wave" state="listening" level={0.5} />);
    const off = renderToStaticMarkup(<Folder model="animated" color={null} scale={1} motion="wave" state="paused" level={0.5} />);
    expect(on).toContain("--lvl:0.500");
    expect(off).toContain("--lvl:0.000");
  });

  it("clamps the scale and applies the user color", () => {
    const html = renderToStaticMarkup(<Folder model="metallic" color="#112233" scale={3} motion="stairs" state="idle" />);
    expect(html).toContain("--s:1.25");
    expect(html).toContain("--fc:#112233");
    expect(html).toContain('data-motion="stairs"');
  });

  it("the pill is minimal: five level bars, a badge only when finished", () => {
    const html = renderToStaticMarkup(<Folder model="pill" color={null} scale={1} motion="wave" state="listening" level={1} />);
    expect(html.match(/--k:/g)?.length).toBe(5);
    expect(html).not.toContain("ctf__badge");
    expect(renderToStaticMarkup(<Folder model="pill" color={null} scale={1} motion="wave" state="done" />)).toContain("ctf__badge--done");
  });

  it("the light edge folder has a lit lip on its front", () => {
    const html = renderToStaticMarkup(<Folder model="edge" color={null} scale={1} motion="wave" state="listening" level={0.5} />);
    expect(html).toContain("ctf__lip");
    expect(html).toContain("--fc:#54e0d0");
  });

  it("the glass folder draws the voice wave on its front paper", () => {
    const html = renderToStaticMarkup(<Folder model="glass" color={null} scale={1} motion="wave" state="listening" level={0.5} />);
    expect(html.match(/ctf__wave-bar/g)?.length).toBe(8);
    expect(html).toContain("--fc:#54e0d0");
  });

  it("the bellows folder opens four pleats with the voice and has no papers", () => {
    const html = renderToStaticMarkup(<Folder model="bellows" color={null} scale={1} motion="wave" state="listening" level={0.5} />);
    expect(html.match(/"ctf-bellows__pleat"/g)?.length).toBe(4);
    expect(html).toContain("ctf-bellows__slot");
    expect(html).not.toContain("ctf__paper");
    expect(html).toContain("--fc:#54e0d0");
    expect(renderToStaticMarkup(<Folder model="bellows" color={null} scale={1} motion="wave" state="done" />)).toContain("ctf__badge--done");
  });

  it("the grille folder keeps its light behind a microphone grille", () => {
    const html = renderToStaticMarkup(<Folder model="grille" color="#112233" scale={1} motion="wave" state="transcribing" />);
    for (const part of ["ctf-grille__light", "ctf-grille__sweep", "ctf-grille__mesh"]) expect(html).toContain(part);
    expect(html).not.toContain("ctf__paper");
    expect(html).toContain("--fc:#112233");
    expect(renderToStaticMarkup(<Folder model="grille" color={null} scale={1} motion="wave" state="done" />)).toContain("ctf__badge--done");
  });

  it("the light stroke is an outline with three writing lines and no papers", () => {
    const html = renderToStaticMarkup(<Folder model="line" color="#112233" scale={1} motion="wave" state="listening" level={0.5} />);
    expect(html).toContain("ctf-line__stroke");
    expect(html.match(/ctf-line__row/g)?.length).toBe(3);
    expect(html).not.toContain("ctf__paper");
    expect(html).toContain("--fc:#112233");
    expect(renderToStaticMarkup(<Folder model="line" color={null} scale={1} motion="wave" state="done" />)).toContain("ctf__badge--done");
  });
});
