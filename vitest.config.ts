import { defineConfig, mergeConfig } from "vitest/config";
import base from "./vite.config.ts";

// Building a DOM takes longer than running most test files, so only component
// tests get one. A plain `.test.ts` that needs it says so on its first line:
// `// @vitest-environment jsdom`.
export default mergeConfig(
  base,
  defineConfig({
    test: {
      projects: [
        { extends: true, test: { name: "logic", environment: "node", include: ["src/**/*.test.ts", "scripts/**/*.test.mjs"] } },
        { extends: true, test: { name: "dom", environment: "jsdom", include: ["src/**/*.test.tsx"] } },
      ],
    },
  }),
);
