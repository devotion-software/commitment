// See https://svelte.dev/docs/kit/types#app.d.ts

declare global {
  /** The app version from package.json, injected by Vite's `define`. */
  const __APP_VERSION__: string;

  interface ImportMetaEnv {
    readonly VITE_SENTRY_DSN?: string;
  }
}

export {};
