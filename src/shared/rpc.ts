import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { AppError } from "./types";

/** Error thrown by `call` — always carries a user-facing Spanish message. */
export class RpcError extends Error {
  code: string;
  detail?: string;
  constructor(e: AppError) {
    super(e.message);
    this.code = e.code;
    this.detail = e.detail;
  }
}

function toRpcError(e: unknown): RpcError {
  if (e && typeof e === "object" && "code" in e && "message" in e) return new RpcError(e as AppError);
  return new RpcError({ code: "internal", message: "Algo salió mal", detail: String(e) });
}

/** JSON RPC into a Rust module: `call("dictation", "toggle")`. */
export async function call<T = unknown>(module: string, method: string, args?: unknown): Promise<T> {
  try {
    return await invoke<T>("rpc", { module, method, args: args ?? null });
  } catch (e) {
    throw toRpcError(e);
  }
}

/** Binary RPC: raw bytes body plus JSON args in headers. */
export async function callBin<T = unknown>(module: string, method: string, body: Uint8Array | ArrayBuffer, args?: unknown): Promise<T> {
  try {
    return await invoke<T>("rpc_bin", body instanceof ArrayBuffer ? new Uint8Array(body) : body, {
      headers: {
        "x-module": module,
        "x-method": method,
        "x-args": encodeURIComponent(JSON.stringify(args ?? null)),
      },
    });
  } catch (e) {
    throw toRpcError(e);
  }
}

/** Subscribe to a Rust event; returns an unsubscribe function. */
export function on<T>(event: string, cb: (payload: T) => void): () => void {
  let un: UnlistenFn | null = null;
  let dead = false;
  listen<T>(event, (e) => cb(e.payload)).then((u) => {
    if (dead) u();
    else un = u;
  });
  return () => {
    dead = true;
    un?.();
  };
}

/**
 * Subscribe to an event aimed at THIS window (Rust `emit_to(label, …)`), e.g.
 * `popup:opened`. `on()` hears events sent to every window.
 */
export function onSelf<T>(event: string, cb: (payload: T) => void): () => void {
  let un: UnlistenFn | null = null;
  let dead = false;
  getCurrentWebviewWindow()
    .listen<T>(event, (e) => cb(e.payload))
    .then((u) => {
      if (dead) u();
      else un = u;
    });
  return () => {
    dead = true;
    un?.();
  };
}

/** URL for the `ct` binary protocol: `ctUrl("capture/frame/0")`. */
export function ctUrl(path: string): string {
  // Windows/Android serve custom schemes as http://<scheme>.localhost/.
  const isWindows = navigator.userAgent.includes("Windows");
  return isWindows ? `http://ct.localhost/${path}` : `ct://localhost/${path}`;
}
