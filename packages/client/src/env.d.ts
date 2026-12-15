declare module "*.css";

interface ImportMetaEnv {
  readonly DEV?: boolean;
  readonly PROD?: boolean;
  readonly MK_ASSETS_BASE_URL?: string;
  readonly MK_RUST_SERVER_URL?: string;
}
