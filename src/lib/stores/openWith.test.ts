import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('$lib/commands/config', () => ({
  getSetting: vi.fn().mockResolvedValue(null),
  setSetting: vi.fn().mockResolvedValue(undefined),
}));
vi.mock('$lib/commands/advanced', () => ({
  openInExternalEditor: vi.fn().mockResolvedValue(undefined),
}));

import * as config from '$lib/commands/config';
import * as adv from '$lib/commands/advanced';
import { OpenWithStore, appName, extensionOf, normaliseExtension } from './openWith.svelte';

beforeEach(() => vi.clearAllMocks());

describe('helpers', () => {
  it('reads extensions and app names', () => {
    expect(extensionOf('src/App.Svelte')).toBe('svelte');
    expect(extensionOf('Makefile')).toBe('');
    expect(normaliseExtension(' *.MD ')).toBe('md');
    expect(appName('/Applications/Visual Studio Code.app')).toBe('Visual Studio Code');
  });
});

describe('OpenWithStore', () => {
  it('opens in the OS default until an app is set', async () => {
    const s = new OpenWithStore();
    await s.open('/repo', 'a.ts');
    expect(adv.openInExternalEditor).toHaveBeenCalledWith('/repo', 'a.ts', null);
    expect(s.label('a.ts')).toBe('Open in default app');
  });

  it('an extension override beats the default app, and both persist', async () => {
    const s = new OpenWithStore();
    await s.setDefault('/Applications/Zed.app');
    await s.setForExtension('.MD', '/Applications/Typora.app');
    expect(s.appFor('README.md')).toBe('/Applications/Typora.app');
    expect(s.appFor('a.ts')).toBe('/Applications/Zed.app');
    expect(s.label('README.md')).toBe('Open in Typora');
    const saved = JSON.parse(vi.mocked(config.setSetting).mock.calls.at(-1)![1]);
    expect(saved).toEqual({
      defaultApp: '/Applications/Zed.app',
      byExtension: { md: '/Applications/Typora.app' },
    });
    await s.removeExtension('md');
    expect(s.appFor('README.md')).toBe('/Applications/Zed.app');
  });

  it('loads what was saved', async () => {
    vi.mocked(config.getSetting).mockResolvedValueOnce(
      JSON.stringify({ defaultApp: null, byExtension: { png: 'Preview' } }),
    );
    const s = new OpenWithStore();
    await s.load();
    expect(s.appFor('logo.PNG')).toBe('Preview');
  });
});
