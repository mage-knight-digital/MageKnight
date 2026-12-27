declare module "*.css";
declare module "*.webp";
declare module "*.png";
declare const __MK_E2E__: boolean;

interface ImportMetaEnv {
  readonly DEV?: boolean;
  readonly PROD?: boolean;
  readonly MK_ASSETS_BASE_URL?: string;
  readonly MK_RUST_SERVER_URL?: string;
}
