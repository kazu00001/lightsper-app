// A user action that fails says so with a toast instead of doing nothing.

import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ app: { toast: vi.fn(() => Promise.resolve(true)) } }));
vi.mock("./api", () => api);

import { orTell } from "./tell";

const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => api.app.toast.mockClear());

describe("orTell", () => {
  it("stays quiet when the action works", async () => {
    orTell(Promise.resolve(true), "No se pudo abrir la carpeta.");
    await settle();
    expect(api.app.toast).not.toHaveBeenCalled();
  });

  it("shows the given message as an error toast when the action fails", async () => {
    orTell(Promise.reject(new Error("")), "No se pudo abrir la carpeta.");
    await settle();
    expect(api.app.toast).toHaveBeenCalledWith("No se pudo abrir la carpeta.", "error");
  });

  it("prefers the reason the app gives", async () => {
    orTell(Promise.reject({ code: "not_found", message: "Esa carpeta ya no existe." }), "No se pudo abrir la carpeta.");
    await settle();
    expect(api.app.toast).toHaveBeenCalledWith("Esa carpeta ya no existe.", "error");
  });

  it("never throws when the toast itself fails", async () => {
    api.app.toast.mockImplementationOnce(() => Promise.reject(new Error("no window")));
    orTell(Promise.reject(new Error("x")), "No se pudo copiar el texto.");
    await settle();
    expect(api.app.toast).toHaveBeenCalledTimes(1);
  });
});
