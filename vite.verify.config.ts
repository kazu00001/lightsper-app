import { defineConfig, mergeConfig } from "vite";
import base from "./vite.config.ts";

// `npm run verify`: the app's windows in a plain browser, with a fake backend
// (src/verify/). Own port, so it runs next to `tauri dev`.
export default mergeConfig(
  base,
  defineConfig({
    server: { port: 1421, open: false },
    plugins: [
      {
        name: "lightsper-verify",
        apply: "serve",
        transformIndexHtml: {
          order: "pre",
          handler: (_html, { path }) =>
            /^\/\w+\.html$/.test(path) ? [{ tag: "script", attrs: { type: "module", src: "/src/verify/mock.ts" }, injectTo: "head" }] : [],
        },
      },
    ],
  }),
);
