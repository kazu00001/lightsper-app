// Export and import go through the native dialogs, then the settings RPC.

import { beforeEach, describe, expect, it, vi } from "vitest";

const dialog = vi.hoisted(() => ({ save: vi.fn(), open: vi.fn() }));
const api = vi.hoisted(() => ({ settingsApi: { exportTo: vi.fn(), importFrom: vi.fn() } }));
vi.mock("@tauri-apps/plugin-dialog", () => dialog);
vi.mock("../../shared/api", () => api);

import { exportFileName, exportSettings, importSettings } from "./backup";

beforeEach(() => vi.resetAllMocks());

describe("exportFileName", () => {
  it("is dated with the local day", () => {
    expect(exportFileName(new Date(2026, 11, 3, 23, 59))).toBe("lightsper-configuracion-2026-12-03.json");
  });
});

describe("exportSettings", () => {
  it("writes to the chosen path", async () => {
    dialog.save.mockResolvedValue("C:\\x\\cfg.json");
    api.settingsApi.exportTo.mockResolvedValue(true);
    expect(await exportSettings(new Date(2026, 0, 2))).toBe("done");
    expect(dialog.save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: "lightsper-configuracion-2026-01-02.json", filters: [{ name: "Configuración de Lightsper", extensions: ["json"] }] }));
    expect(api.settingsApi.exportTo).toHaveBeenCalledWith("C:\\x\\cfg.json");
  });

  it("does nothing when the dialog is cancelled", async () => {
    dialog.save.mockResolvedValue(null);
    expect(await exportSettings()).toBe("cancelled");
    expect(api.settingsApi.exportTo).not.toHaveBeenCalled();
  });
});

describe("importSettings", () => {
  it("applies the chosen file", async () => {
    dialog.open.mockResolvedValue("C:\\x\\cfg.json");
    api.settingsApi.importFrom.mockResolvedValue({});
    expect(await importSettings()).toBe("done");
    expect(dialog.open).toHaveBeenCalledWith(expect.objectContaining({ multiple: false, directory: false }));
    expect(api.settingsApi.importFrom).toHaveBeenCalledWith("C:\\x\\cfg.json");
  });

  it("does nothing when the dialog is cancelled", async () => {
    dialog.open.mockResolvedValue(null);
    expect(await importSettings()).toBe("cancelled");
    expect(api.settingsApi.importFrom).not.toHaveBeenCalled();
  });

  it("lets a bad-file error through for the screen to show", async () => {
    dialog.open.mockResolvedValue("C:\\x\\bad.json");
    api.settingsApi.importFrom.mockRejectedValue({ code: "bad_import", message: "El archivo no es una configuración válida: no es un JSON." });
    await expect(importSettings()).rejects.toMatchObject({ message: expect.stringContaining("configuración") });
  });
});
