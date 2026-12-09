import { describe, it, expect, beforeEach, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import {
  ThemeStore,
  BUILTIN_THEMES,
  loadTheme,
  resolveMatchSystem,
  useTheme,
  __resetThemeStore,
} from './theme.svelte';
import type { ThemeData } from '$lib/types';

const mockInvoke = vi.mocked(invoke);

describe('ThemeStore', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetThemeStore();
    document.documentElement.removeAttribute('data-theme');
    mockInvoke.mockReset();
  });

  it('defaults to graphite when nothing is stored', () => {
    expect(loadTheme()).toBe('graphite');
    expect(new ThemeStore().current).toBe('graphite');
  });

  it('loads a persisted theme name', () => {
    localStorage.setItem('commitment_theme', 'dark');
    expect(loadTheme()).toBe('dark');
  });

  it('persists and applies on set', () => {
    const store = new ThemeStore();
    store.set('high-contrast');
    expect(store.current).toBe('high-contrast');
    expect(localStorage.getItem('commitment_theme')).toBe('high-contrast');
    expect(document.documentElement.getAttribute('data-theme')).toBe('high-contrast');
  });

  it('cycles through the built-in themes and wraps', () => {
    const store = new ThemeStore();
    expect(store.current).toBe('graphite');
    for (const name of [...BUILTIN_THEMES.slice(1), BUILTIN_THEMES[0]]) {
      store.cycle();
      expect(store.current).toBe(name);
    }
  });

  it('match-system resolves to graphite or daylight and follows the OS', () => {
    let dark = true;
    const listeners: (() => void)[] = [];
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({
      get matches() {
        return dark;
      },
      media: query,
      addEventListener: (_: string, cb: () => void) => listeners.push(cb),
      removeEventListener: (_: string, cb: () => void) => {
        listeners.splice(listeners.indexOf(cb), 1);
      },
    })) as unknown as typeof window.matchMedia;
    try {
      const store = new ThemeStore();
      store.set('match-system');
      expect(document.documentElement.getAttribute('data-theme')).toBe('graphite');
      dark = false;
      listeners.forEach((cb) => cb());
      expect(document.documentElement.getAttribute('data-theme')).toBe('daylight');
      // Leaving match-system stops listening.
      store.set('espresso');
      expect(listeners).toHaveLength(0);
      expect(document.documentElement.getAttribute('data-theme')).toBe('espresso');
    } finally {
      window.matchMedia = original;
    }
  });

  it('a custom theme cycles back into the built-ins', () => {
    const store = new ThemeStore();
    store.set('ocean');
    store.cycle();
    // Not found in the built-in list → cycle restarts at the first built-in.
    expect(store.current).toBe('graphite');
  });

  it('loadCustomThemes merges custom names into `all`', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'themes_list') return [{ name: 'ocean', extends: 'dark' }];
      if (cmd === 'themes_read')
        return { name: 'ocean', extends: 'dark', variables: { '--color-accent': '#0af' } };
      return undefined;
    });
    const store = new ThemeStore();
    await store.loadCustomThemes();
    expect(store.customThemes).toHaveLength(1);
    expect(store.customThemes[0].variables['--color-accent']).toBe('#0af');
    expect(store.all).toContain('ocean');
    expect(store.all).toContain('dark');
  });

  it('applying a custom theme sets its base and inline variables', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'themes_list') return [{ name: 'ocean', extends: 'dark' }];
      if (cmd === 'themes_read')
        return { name: 'ocean', extends: 'dark', variables: { '--color-accent': '#00aaff' } };
      return undefined;
    });
    const store = new ThemeStore();
    store.set('ocean');
    await store.loadCustomThemes();
    // data-theme resolves to the base built-in so color-scheme stays correct...
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    // ...and the theme's variables are written inline.
    expect(document.documentElement.style.getPropertyValue('--color-accent')).toBe('#00aaff');
  });

  it('loadCustomThemes tolerates a backend failure', async () => {
    mockInvoke.mockRejectedValue(new Error('no fs'));
    const store = new ThemeStore();
    await store.loadCustomThemes();
    expect(store.customThemes).toHaveLength(0);
  });

  it('useTheme returns a stable singleton', () => {
    expect(useTheme()).toBe(useTheme());
  });

  it('falls back to graphite when storage throws, and still applies on set', () => {
    const get = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied');
    });
    const put = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('denied');
    });
    try {
      expect(loadTheme()).toBe('graphite');
      const store = new ThemeStore();
      store.set('espresso');
      expect(store.current).toBe('espresso');
      expect(document.documentElement.getAttribute('data-theme')).toBe('espresso');
    } finally {
      get.mockRestore();
      put.mockRestore();
    }
  });

  it('match-system resolves to daylight when matchMedia is missing', () => {
    const original = window.matchMedia;
    // @ts-expect-error simulating an environment without matchMedia
    delete window.matchMedia;
    try {
      expect(resolveMatchSystem()).toBe('daylight');
      const store = new ThemeStore();
      store.set('match-system');
      expect(document.documentElement.getAttribute('data-theme')).toBe('daylight');
    } finally {
      window.matchMedia = original;
    }
  });

  it('isBuiltin tells built-in themes from custom ones', () => {
    const store = new ThemeStore();
    expect(store.isBuiltin('daylight')).toBe(true);
    expect(store.isBuiltin('ocean')).toBe(false);
  });

  describe('custom themes', () => {
    const root = () => document.documentElement;
    let written: Record<string, ThemeData>;

    function theme(name: string, ext: string, variables: Record<string, string> = {}): ThemeData {
      return { name, extends: ext, variables };
    }

    beforeEach(() => {
      written = {};
      root().removeAttribute('style');
      mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
        const a = (args ?? {}) as Record<string, unknown>;
        if (cmd === 'themes_write') {
          written[a.name as string] = a.data as ThemeData;
          return undefined;
        }
        return undefined;
      });
    });

    it('a theme extending another custom theme resolves to the built-in at the bottom', () => {
      const store = new ThemeStore();
      store.customThemes = [theme('deep', 'ocean'), theme('ocean', 'dark')];
      store.set('deep');
      expect(root().getAttribute('data-theme')).toBe('dark');
    });

    it('a broken or circular extends chain falls back to graphite', () => {
      const store = new ThemeStore();
      store.customThemes = [theme('a', 'b'), theme('b', 'a'), theme('orphan', 'missing')];
      store.set('a');
      expect(root().getAttribute('data-theme')).toBe('graphite');
      store.set('orphan');
      expect(root().getAttribute('data-theme')).toBe('graphite');
    });

    it('switching theme removes the variables the last one wrote, and skips empty ones', () => {
      const store = new ThemeStore();
      root().style.setProperty('--unrelated', '1px');
      store.customThemes = [theme('ocean', 'dark', { '--color-accent': '#0af', '--empty': '' })];
      store.set('ocean');
      expect(root().style.getPropertyValue('--color-accent')).toBe('#0af');
      expect(root().style.getPropertyValue('--empty')).toBe('');
      store.set('daylight');
      expect(root().style.getPropertyValue('--color-accent')).toBe('');
      expect(root().style.getPropertyValue('--unrelated')).toBe('1px');
    });

    it('resolveBaseVariables copies a custom base and reads a built-in from the stylesheets', () => {
      const store = new ThemeStore();
      store.customThemes = [theme('ocean', 'dark', { '--color-accent': '#0af' })];
      const copy = store.resolveBaseVariables('ocean');
      expect(copy).toEqual({ '--color-accent': '#0af' });
      copy['--color-accent'] = 'changed';
      expect(store.customThemes[0].variables['--color-accent']).toBe('#0af');

      const style = document.createElement('style');
      style.textContent = `
        :root { --color-bg-primary: #111; --color-bg-secondary: #222; }
        [data-theme='dark'] { --color-bg-primary: #000; }
        @media (min-width: 1px) { [data-theme="dark"], .x { --color-bg-secondary: #010101; } }
        [data-theme='daylight'] { --color-bg-primary: #fff; }
      `;
      document.head.appendChild(style);
      try {
        const dark = store.resolveBaseVariables('dark');
        expect(dark['--color-bg-primary']).toBe('#000');
        expect(dark['--color-bg-secondary']).toBe('#010101');
        // A theme without its own value inherits :root's.
        const hc = store.resolveBaseVariables('high-contrast');
        expect(hc['--color-bg-primary']).toBe('#111');
        expect(hc['--color-bg-secondary']).toBe('#222');
        // Variables declared nowhere are left out.
        expect(hc['--panel-spacing']).toBeUndefined();
      } finally {
        style.remove();
      }
    });

    it('create writes a snapshot of the base, sorts it in and selects it', async () => {
      const store = new ThemeStore();
      store.customThemes = [theme('zebra', 'dark'), theme('ocean', 'dark', { '--a': '1' })];
      const data = await store.create('  forest ', 'ocean');
      expect(data).toEqual({ name: 'forest', extends: 'ocean', variables: { '--a': '1' } });
      expect(written.forest).toEqual(data);
      expect(store.customThemes.map((t) => t.name)).toEqual(['forest', 'ocean', 'zebra']);
      expect(store.current).toBe('forest');
      expect(localStorage.getItem('commitment_theme')).toBe('forest');
    });

    it('previewVariable applies live only for the active theme; persist writes it', async () => {
      const store = new ThemeStore();
      store.customThemes = [theme('ocean', 'dark'), theme('forest', 'dark')];
      store.set('ocean');
      store.previewVariable('ocean', '--color-accent', '#123456');
      expect(root().style.getPropertyValue('--color-accent')).toBe('#123456');
      store.previewVariable('forest', '--color-accent', '#abcdef');
      expect(root().style.getPropertyValue('--color-accent')).toBe('#123456');
      expect(store.customThemes[1].variables['--color-accent']).toBe('#abcdef');
      // Unknown themes are ignored.
      store.previewVariable('nope', '--x', '1');
      await store.persist('nope');
      expect(mockInvoke).not.toHaveBeenCalled();

      await store.saveVariable('ocean', '--color-bg', '#000');
      expect(written.ocean.variables).toEqual({
        '--color-accent': '#123456',
        '--color-bg': '#000',
      });
      // The previewed variable is cleaned up on switching away.
      store.set('dark');
      expect(root().style.getPropertyValue('--color-accent')).toBe('');
    });

    it('rename renames on disk, re-sorts, and follows the selection', async () => {
      mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
        const a = args as Record<string, string>;
        if (cmd === 'themes_rename') return { name: a.newName, extends: 'dark' };
        return undefined;
      });
      const store = new ThemeStore();
      store.customThemes = [theme('alpha', 'dark'), theme('ocean', 'dark')];
      store.set('ocean');
      await store.rename('ocean', '  aaa ');
      expect(mockInvoke).toHaveBeenCalledWith('themes_rename', {
        oldName: 'ocean',
        newName: 'aaa',
      });
      expect(store.customThemes.map((t) => t.name)).toEqual(['aaa', 'alpha']);
      expect(store.current).toBe('aaa');

      // Renaming a theme that isn't selected leaves the selection alone.
      await store.rename('alpha', 'beta');
      expect(store.current).toBe('aaa');

      mockInvoke.mockClear();
      await store.rename('aaa', '   ');
      await store.rename('aaa', 'aaa');
      expect(mockInvoke).not.toHaveBeenCalled();
    });

    it('remove deletes it and falls back to graphite if it was selected', async () => {
      const store = new ThemeStore();
      store.customThemes = [theme('ocean', 'dark'), theme('forest', 'dark')];
      store.set('forest');
      await store.remove('ocean');
      expect(mockInvoke).toHaveBeenCalledWith('themes_delete', { name: 'ocean' });
      expect(store.current).toBe('forest');
      await store.remove('forest');
      expect(store.customThemes).toEqual([]);
      expect(store.current).toBe('graphite');
    });

    it('duplicate copies on disk, reads it back and selects it', async () => {
      mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
        const a = args as Record<string, string>;
        if (cmd === 'themes_duplicate') return { name: a.newName, extends: 'dark' };
        if (cmd === 'themes_read') return theme(a.name, 'dark', { '--a': '2' });
        return undefined;
      });
      const store = new ThemeStore();
      store.customThemes = [theme('ocean', 'dark')];
      const data = await store.duplicate('ocean', ' copy ');
      expect(mockInvoke).toHaveBeenCalledWith('themes_duplicate', {
        source: 'ocean',
        newName: 'copy',
      });
      expect(data.name).toBe('copy');
      expect(store.customThemes.map((t) => t.name)).toEqual(['copy', 'ocean']);
      expect(store.current).toBe('copy');
    });

    it('export passes the file path through', async () => {
      const store = new ThemeStore();
      await store.export('ocean', '/tmp/ocean.json');
      expect(mockInvoke).toHaveBeenCalledWith('themes_export', {
        name: 'ocean',
        filePath: '/tmp/ocean.json',
      });
    });

    it('import adds a new theme, or replaces one of the same name, and selects it', async () => {
      let version = '1';
      mockInvoke.mockImplementation(async (cmd: string) => {
        if (cmd === 'themes_import') return { name: 'ocean', extends: 'dark' };
        if (cmd === 'themes_read') return theme('ocean', 'dark', { '--v': version });
        return undefined;
      });
      const store = new ThemeStore();
      store.customThemes = [theme('zebra', 'dark')];
      expect(await store.import('/x/ocean.json')).toBe('ocean');
      expect(mockInvoke).toHaveBeenCalledWith('themes_import', { filePath: '/x/ocean.json' });
      expect(store.customThemes.map((t) => t.name)).toEqual(['ocean', 'zebra']);
      expect(store.current).toBe('ocean');

      version = '2';
      await store.import('/x/ocean.json');
      expect(store.customThemes).toHaveLength(2);
      expect(store.customThemes[0].variables['--v']).toBe('2');
    });
  });
});
