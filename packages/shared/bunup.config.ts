import { defineConfig } from "bunup";

export default defineConfig({
  entry: ["src/index.ts"],
  outDir: "dist",
  format: ["esm", "cjs"],
  dts: {
    // TypeScript 7 (tsc) is already the native Go compiler
    inferTypes: true,
  },
  clean: true,
});
