/**
 * UI tests for comparing a changed image in the diff viewer (GitHub
 * Desktop-style): 2-up, swipe, onion skin and difference.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import type { FileDiff } from '$lib/types';
import DiffViewer from '$lib/components/DiffViewer.svelte';
import { formatBytes, imageMime } from '$lib/components/ImageDiff.svelte';

function imageDiff(over: Partial<FileDiff> = {}): FileDiff {
  return {
    path: 'assets/logo.png',
    oldPath: null,
    status: 'modified',
    binary: true,
    hunks: [],
    oldOid: 'aaaa',
    newOid: null,
    ...over,
  };
}

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === 'read_image') return new ArrayBuffer(2048);
    return undefined;
  });
  let n = 0;
  URL.createObjectURL = vi.fn(() => `blob:test/${(n += 1)}`);
  URL.revokeObjectURL = vi.fn();
  HTMLImageElement.prototype.decode = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(HTMLImageElement.prototype, 'naturalWidth', {
    configurable: true,
    get: () => 64,
  });
  Object.defineProperty(HTMLImageElement.prototype, 'naturalHeight', {
    configurable: true,
    get: () => 32,
  });
});

describe('image diff', () => {
  it('loads the old blob and the working-tree file, and shows them 2-up', async () => {
    render(DiffViewer, { diff: imageDiff(), repoPath: '/repo' });
    expect(await screen.findByAltText('Before')).toBeInTheDocument();
    expect(screen.getByAltText('After')).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith('read_image', { path: '/repo', oid: 'aaaa', file: null });
    expect(invoke).toHaveBeenCalledWith('read_image', {
      path: '/repo',
      oid: null,
      file: 'assets/logo.png',
    });
    expect(screen.getAllByText('64 × 32 · 2.0 KB')).toHaveLength(2);
    expect(screen.getByRole('tab', { name: '2-up' })).toHaveAttribute('aria-selected', 'true');
  });

  it('switches to swipe, onion skin and difference', async () => {
    render(DiffViewer, { diff: imageDiff(), repoPath: '/repo' });
    await screen.findByAltText('Before');

    await fireEvent.click(screen.getByRole('tab', { name: 'Swipe' }));
    const swipe = screen.getByRole('slider', { name: 'Swipe position' });
    await fireEvent.input(swipe, { target: { value: '25' } });
    expect(screen.getByAltText('After').getAttribute('style')).toMatch(/inset\(0 0 0 25%\)/);

    await fireEvent.click(screen.getByRole('tab', { name: 'Onion skin' }));
    const onion = screen.getByRole('slider', { name: 'After image opacity' });
    await fireEvent.input(onion, { target: { value: '30' } });
    expect(screen.getByAltText('After').getAttribute('style')).toMatch(/opacity:\s*0\.3/);

    await fireEvent.click(screen.getByRole('tab', { name: 'Difference' }));
    expect(screen.queryByRole('slider')).not.toBeInTheDocument();
    expect(screen.getByText(/Unchanged pixels are black/)).toBeInTheDocument();
  });

  it('shows just the one image for an added file', async () => {
    render(DiffViewer, {
      diff: imageDiff({ status: 'new', oldOid: null, newOid: 'bbbb' }),
      repoPath: '/repo',
    });
    expect(await screen.findByAltText('Added image')).toBeInTheDocument();
    expect(screen.queryByRole('tab')).not.toBeInTheDocument();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('keeps the binary placeholder without a repository (PR diffs) or for non-images', () => {
    render(DiffViewer, { diff: imageDiff() });
    expect(screen.getByText(/Binary file/)).toBeInTheDocument();
    expect(imageMime('archive.zip')).toBeNull();
    expect(imageMime('photo.JPG')).toBe('image/jpeg');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(3 * 1024 * 1024)).toBe('3.0 MB');
  });
});
