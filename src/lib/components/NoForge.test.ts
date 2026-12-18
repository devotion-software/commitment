import { describe, it, expect } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import NoForge from './NoForge.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';

function fakeRepo(remotes: { name: string; url: string }[]) {
  return {
    remotes,
    addRemoteOpen: false,
    settingsOpen: false,
    publishOpen: false,
  } as unknown as RepoStore;
}

describe('NoForge', () => {
  it('with no remote, offers Publish to GitHub…', async () => {
    const repo = fakeRepo([]);
    render(NoForge, { props: { repo, what: 'pull requests', hosts: 'GitHub or GitLab' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Publish to GitHub…' }));
    expect(repo.publishOpen).toBe(true);
  });

  it('with no remote, says so and offers Add remote…', async () => {
    const repo = fakeRepo([]);
    render(NoForge, { props: { repo, what: 'pull requests', hosts: 'GitHub or GitLab' } });
    expect(screen.getByText(/has no remote yet/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit remotes…' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Add remote…' }));
    expect(repo.addRemoteOpen).toBe(true);
  });

  it("with a remote elsewhere, says it isn't on a supported host and offers Edit remotes…", async () => {
    const repo = fakeRepo([{ name: 'origin', url: 'git@example.com:me/x.git' }]);
    render(NoForge, { props: { repo, what: 'checks', hosts: 'GitHub or GitLab' } });
    expect(screen.getByText(/remote isn't on GitHub or GitLab/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Publish to GitHub…' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Edit remotes…' }));
    expect(repo.settingsOpen).toBe(true);
  });
});
