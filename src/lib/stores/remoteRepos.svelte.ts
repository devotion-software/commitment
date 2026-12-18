import { describeError } from '$lib/errors';
/**
 * The repositories each linked account can reach, for the Clone dialog and
 * for linking a folder to a remote. Kept for the session, so reopening either
 * is instant; a failed list is tried again next time.
 */
import { untrack } from 'svelte';
import { listAccountRepos, type RemoteRepo } from '$lib/commands/forge';
import type { Account } from '$lib/types';

export type AccountRepos = { loading: boolean; error: string | null; repos: RemoteRepo[] };

/** One repository in a list of them: `key` is unique across accounts. */
export type RemoteRepoItem = { key: string; repo: RemoteRepo; account: Account };

const cache = new Map<string, RemoteRepo[]>();
const inflight = new Set<string>();
let byAccount = $state<Record<string, AccountRepos>>({});

async function load(a: Account) {
  inflight.add(a.id);
  byAccount[a.id] = { loading: true, error: null, repos: [] };
  try {
    const repos = await listAccountRepos(a.id);
    cache.set(a.id, repos);
    byAccount[a.id] = { loading: false, error: null, repos };
  } catch (e) {
    byAccount[a.id] = { loading: false, error: describeError(e).message, repos: [] };
  } finally {
    inflight.delete(a.id);
  }
}

/** The accounts that can list repositories (not plain Git credentials). */
export function forgeAccounts(accounts: Account[]): Account[] {
  return accounts.filter((a) => a.provider !== 'generic');
}

export function useRemoteRepos() {
  return {
    get byAccount() {
      return byAccount;
    },
    /** List each account's repositories, unless already listed or listing.
     *  Safe in an effect: it reads nothing reactive. */
    loadAll(accounts: Account[]) {
      untrack(() => {
        for (const a of forgeAccounts(accounts)) {
          const cached = cache.get(a.id);
          if (cached) byAccount[a.id] = { loading: false, error: null, repos: cached };
          else if (!inflight.has(a.id)) void load(a);
        }
      });
    },
    /** Every listed repository: for each account, yours first, then each
     *  owner by name, in the forge's order (most recently active first). */
    items(accounts: Account[]): RemoteRepoItem[] {
      const all: RemoteRepoItem[] = [];
      for (const a of forgeAccounts(accounts)) {
        const repos = byAccount[a.id]?.repos ?? [];
        const mine = (r: RemoteRepo) => r.owner.toLowerCase() === a.username.toLowerCase();
        const ordered = [...repos].sort(
          (x, y) => Number(mine(y)) - Number(mine(x)) || x.owner.localeCompare(y.owner),
        );
        for (const repo of ordered) all.push({ key: `${a.id}:${repo.fullName}`, repo, account: a });
      }
      return all;
    },
  };
}

/** A name compared loosely: case, spaces, dashes, dots and underscores aside
 *  ("My_Project" ≈ "my-project"). */
function loose(name: string): string {
  return name.toLowerCase().replace(/[\s._-]+/g, '');
}

/** The repository a folder called `folderName` most likely belongs to: one
 *  whose name matches it (loosely), preferring the account owner's own. */
export function suggestRepo(items: RemoteRepoItem[], folderName: string): RemoteRepoItem | null {
  const want = loose(folderName);
  if (!want) return null;
  const matches = items.filter((i) => loose(i.repo.name) === want);
  return (
    matches.find((i) => i.repo.owner.toLowerCase() === i.account.username.toLowerCase()) ??
    matches[0] ??
    null
  );
}

/** Test-only. */
export function __resetRemoteRepos(): void {
  cache.clear();
  inflight.clear();
  byAccount = {};
}
