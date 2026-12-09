import { describe, expect, it } from "vitest";
import { describeError, friendlyMessage, GENERIC } from "./errors";
import { RpcError } from "../shared/rpc";

describe("friendlyMessage", () => {
  it("maps known codes and keeps Rust's Spanish text", () => {
    expect(friendlyMessage(new RpcError({ code: "area_too_small", message: "x" }))).toMatch(/muy chica/);
    expect(friendlyMessage(new RpcError({ code: "other", message: "Algo específico" }))).toBe("Algo específico");
  });
  it("never shows raw English errors", () => {
    expect(friendlyMessage(new Error("The operation is insecure."))).toBe(GENERIC);
    expect(friendlyMessage(new Error("empty"))).toBe(GENERIC);
    expect(friendlyMessage(new RpcError({ code: "internal", message: "Algo salió mal" }))).toBe(GENERIC);
    expect(friendlyMessage("boom")).toBe(GENERIC);
  });
  it("describes errors for the log with their detail", () => {
    expect(describeError(new RpcError({ code: "internal", message: "m", detail: "d" }))).toContain("(d)");
    expect(describeError("x")).toBe("x");
  });
});
