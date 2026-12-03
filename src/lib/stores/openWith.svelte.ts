/**
 * Open-with store — which app opens a file from Changes or History (Settings ›
 * Diff & editor › Open files with). A default app, plus overrides per file
 * extension; with neither set, the OS default for the file type is used.
 * Persisted as one JSON blob in the backend settings table.
 */
import { getSetting, setSetting } from '$lib/commands/config';
import { openInExternalEditor } from '$lib/commands/advanced';

const SETTING_KEY = 'open_with';

export interface OpenWithConfig {
  /** App for every file without an extension override; null: the OS default. */
  defaultApp: string | null;
  /** Extension (lower case, no dot) → app. */
  byExtension: Record<string, string>;
}

/** `src/App.Svelte` → `svelte`; `Makefile` → ''; `.env` → `env`. */
export function extensionOf(file: string): string {
  const name = file.split(/[/\\]/).pop() ?? file;
  const dot = name.lastIndexOf('.');
  return dot < 0 || dot === name.length - 1 ? '' : name.slice(dot + 1).toLowerCase();
}

/** `.TS`, ` ts ` or `*.ts` → `ts`. */
export function normaliseExtension(ext: string): string {
  return ext
    .trim()
    .replace(/^\*?\./, '')
    .toLowerCase();
}

/** `/Applications/Visual Studio Code.app` → `Visual Studio Code`. */
export function appName(app: string): string {
  const base =
    app
      .replace(/[/\\]+$/, '')
      .split(/[/\\]/)
      .pop() ?? app;
  return base.replace(/\.(app|exe)$/i, '');
}

export class OpenWithStore {
  defaultApp = $state<string | null>(null);
  byExtension = $state<Record<string, string>>({});
  loaded = $state(false);

  async load(): Promise<void> {
    try {
      const raw = await getSetting(SETTING_KEY);
      const parsed = raw ? (JSON.parse(raw) as Partial<OpenWithConfig>) : {};
      this.defaultApp = parsed.defaultApp ?? null;
      this.byExtension = { ...(parsed.byExtension ?? {}) };
    } catch {
      // Defaults: the OS decides.
    }
    this.loaded = true;
  }

  async #persist(): Promise<void> {
    const config: OpenWithConfig = { defaultApp: this.defaultApp, byExtension: this.byExtension };
    try {
      await setSetting(SETTING_KEY, JSON.stringify(config));
    } catch {
      // Best-effort: still applies this session.
    }
  }

  async setDefault(app: string | null): Promise<void> {
    this.defaultApp = app?.trim() || null;
    await this.#persist();
  }

  async setForExtension(ext: string, app: string): Promise<void> {
    const key = normaliseExtension(ext);
    if (!key || !app.trim()) return;
    this.byExtension = { ...this.byExtension, [key]: app.trim() };
    await this.#persist();
  }

  async removeExtension(ext: string): Promise<void> {
    const next = { ...this.byExtension };
    delete next[ext];
    this.byExtension = next;
    await this.#persist();
  }

  /** The app for `file`: its extension's, else the default, else null (OS). */
  appFor(file: string): string | null {
    return this.byExtension[extensionOf(file)] ?? this.defaultApp;
  }

  /** "Open in Visual Studio Code" / "Open in default app". */
  label(file: string): string {
    const app = this.appFor(file);
    return app ? `Open in ${appName(app)}` : 'Open in default app';
  }

  /** Open a working-tree file of `repoPath` in its app. */
  async open(repoPath: string, file: string): Promise<void> {
    if (!this.loaded) await this.load();
    await openInExternalEditor(repoPath, file, this.appFor(file));
  }
}

let singleton: OpenWithStore | null = null;

/** Shared app-wide open-with store. */
export function useOpenWith(): OpenWithStore {
  if (!singleton) singleton = new OpenWithStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetOpenWithStore(): void {
  singleton = null;
}
