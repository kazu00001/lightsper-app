import react from "@vitejs/plugin-react";
import { resolve } from "node:path";
import { defineConfig } from "vite";

const pages = ["tray", "settings", "onboarding", "toast", "capture", "dictation", "recorder", "clipboard", "shelf", "recbar", "recframe", "trimmer"];

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: {
    target: "es2022",
    sourcemap: false,
    // One chunk for shared code; each window loads only its own page code.
    rollupOptions: {
      input: Object.fromEntries(pages.map((p) => [p, resolve(import.meta.dirname, `${p}.html`)])),
    },
  },
});
