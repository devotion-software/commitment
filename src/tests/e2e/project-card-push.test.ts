/**
 * Push from the Repositories page: a card with commits its remote hasn't got
 * offers Push ↑n; a branch that tracks nothing offers Publish; a card with
 * commits to pull first offers Pull instead.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import ProjectCard from '$lib/components/ProjectCard.svelte';
import { useProjectInfo } from '$lib/stores/projectInfo.svelte';
import type { ProjectInfo } from '$lib/types';

const project = { path: '/r/app', name: 'app', lastOpened: 0 } as never;

function info(over: Partial<ProjectInfo>): ProjectInfo {
  return {
    branch: 'main',
    detached: false,
    upstream: 'origin/main',
    upstreamGone: false,
    mergedInto: null,
    ahead: 0,
    behind: 0,
    staged: 0,
    modified: 0,
    untracked: 0,
    conflicted: 0,
    remotes: [{ name: 'origin', url: 'git@github.com:a/app.git' }],
    localBranches: 1,
    tags: 0,
    stashes: 0,
    lastCommitTime: null,
    lastCommitAuthor: null,
    lastCommitSummary: null,
    commitCount: 1,
    commitCountCapped: false,
    committers: [],
    committerCount: 0,
    readme: null,
    ...over,
  } as ProjectInfo;
}

function setup(i: ProjectInfo) {
  useProjectInfo().info['/r/app'] = { value: i, error: null, loading: false };
  const onPush = vi.fn();
  const onPull = vi.fn();
  render(ProjectCard, {
    project,
    active: false,
    navIndex: 0,
    selected: true,
    onOpen: vi.fn(),
    onMenu: vi.fn(),
    onReadme: vi.fn(),
    onFetch: vi.fn(),
    onPull,
    onPush,
    pushChord: 'Mod+ArrowUp',
  } as never);
  return { onPush, onPull };
}

describe('Push on a Repositories card', () => {
  beforeEach(() => {
    delete useProjectInfo().info['/r/app'];
  });

  it('offers Push ↑n when the remote is missing commits', async () => {
    const { onPush } = setup(info({ ahead: 2 }));
    const btn = screen.getByRole('button', { name: /Push ↑2/ });
    expect(btn).toHaveAttribute('title', 'Push 2 commits to origin/main');
    await fireEvent.click(btn);
    expect(onPush).toHaveBeenCalled();
  });

  it('offers Publish for a branch that tracks nothing', () => {
    setup(info({ branch: 'wip', upstream: null }));
    expect(screen.getByRole('button', { name: /Publish/ })).toHaveAttribute(
      'title',
      'Publish wip to origin',
    );
  });

  it('offers no Push when there is nothing to push', () => {
    setup(info({ ahead: 0 }));
    expect(screen.queryByRole('button', { name: /Push/ })).toBeNull();
  });

  it('offers Pull, not Push, when both sides have commits', () => {
    setup(info({ ahead: 1, behind: 2 }));
    expect(screen.queryByRole('button', { name: /Push/ })).toBeNull();
    expect(screen.getByRole('button', { name: /Pull ↓2/ })).toBeTruthy();
  });
});
