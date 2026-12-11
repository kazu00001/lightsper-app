// A button the user pressed must never fail without a word.

import { app } from "./api";

/** Runs a user action; when it fails, an error toast says so. The app's own
 *  reason (an RPC error with a code) wins over `message`. */
export function orTell(action: Promise<unknown>, message: string): void {
  void action.catch((e: unknown) => {
    const err = e as { code?: unknown; message?: unknown } | null;
    const reason = typeof err?.code === "string" && typeof err.message === "string" && err.message ? err.message : message;
    void app.toast(reason, "error").catch(() => {});
  });
}
