import { defineConfig, mergeConfig } from "vitest/config";
import base from "./vite.config.ts";

// Same as vite.config.ts, plus the release-script helpers under scripts/.
export default mergeConfig(
  base,
  defineConfig({
    test: { include: ["src/**/*.test.ts", "src/**/*.test.tsx", "scripts/**/*.test.mjs"] },
  }),
);
