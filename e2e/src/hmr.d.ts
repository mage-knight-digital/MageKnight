// Declares Bun's HMR property for `tsc -p e2e/tsconfig.json`, which loads
// `@types/node` instead of `bun-types` while checking imported client modules.
interface ImportMeta {
  readonly hot?: { accept(): void };
}
