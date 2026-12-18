/**
 * Errors from the backend, said plainly, with the step that usually fixes them.
 *
 * The backend sends `{ code, message, detail }`. Most codes carry a sentence of
 * our own already; GIT_ERROR / IO_ERROR carry libgit2's or the OS's text, so
 * the common ones are recognised by their wording and rephrased.
 */
import type { AppError } from '$lib/types';

/** What a button next to the error does. */
export type ErrorAction = 'link-account' | 'pull' | 'retry' | 'skip-hooks';

export interface FriendlyError {
  code: string;
  message: string;
  /** The original text, when `message` rephrased it (for Copy / bug reports). */
  detail: string | null;
  action: ErrorAction | null;
}

const ACTION_LABEL: Record<ErrorAction, string> = {
  'link-account': 'Link account…',
  pull: 'Pull first',
  retry: 'Try again',
  'skip-hooks': 'Push anyway, skipping hooks',
};

export function actionLabel(action: ErrorAction): string {
  return ACTION_LABEL[action];
}

/** Rewordings of raw git / OS text, first match wins. */
const PATTERNS: { test: RegExp; message: string; action: ErrorAction | null }[] = [
  {
    test: /non-?fast-?forward|fetch first|cannot push because a reference that you are trying to update on the remote contains commits/i,
    message: 'The remote has commits you don’t have yet. Pull first, then push again.',
    action: 'pull',
  },
  {
    test: /authentication required|authentication failed|could not authenticate|remote authentication required|invalid credentials/i,
    message:
      'The remote turned down the sign-in. Link an account (or check its token) and try again.',
    action: 'link-account',
  },
  {
    test: /failed to resolve address|could not resolve host|nodename nor servname|network is unreachable|connection refused|timed out|failed to connect/i,
    message: 'Couldn’t reach the remote. Check your connection (or VPN) and try again.',
    action: 'retry',
  },
  {
    test: /\.lock'? exists|index\.lock|could not lock|failed to lock/i,
    message:
      'Another git process is using this repository (a .lock file is in the way). Wait for it to finish, or remove the .lock file if nothing is running.',
    action: 'retry',
  },
  {
    test: /would be overwritten by checkout|conflicts? prevents checkout|\d+ conflicts? prevents? checkout/i,
    message: 'Your uncommitted changes would be overwritten. Commit or stash them first.',
    action: null,
  },
  {
    test: /permission denied|operation not permitted|EACCES/i,
    message: 'The system didn’t allow that (permission denied). Check the folder’s permissions.',
    action: null,
  },
  {
    test: /no space left on device|ENOSPC/i,
    message: 'The disk is full.',
    action: null,
  },
];

/** What went wrong, said plainly, and what to do about it. */
export function describeError(e: unknown): FriendlyError {
  const err = toAppError(e);
  const raw = err.message;
  const keep = (message: string, action: ErrorAction | null = null): FriendlyError => ({
    code: err.code,
    message,
    detail: message === raw ? (err.detail ?? null) : raw,
    action,
  });

  switch (err.code) {
    case 'NO_ACCOUNT':
    case 'ACCOUNT_NOT_FOUND':
      return keep('No linked account for this host. Link one to continue.', 'link-account');
    case 'NO_TOKEN':
      return keep('The linked account has no saved sign-in. Sign in again.', 'link-account');
    case 'AUTH_REQUIRED':
    case 'AUTH_ERROR':
      return keep(
        /[.!?]$/.test(raw) && !/^authentication/i.test(raw)
          ? raw
          : 'The remote turned down the sign-in. Link an account (or check its token) and try again.',
        'link-account',
      );
    case 'NETWORK_ERROR':
      return keep('Couldn’t reach the server. Check your connection and try again.', 'retry');
    case 'HOOK_FAILED':
      // The hook's own words are the useful part. A pre-push refusal can be
      // pushed past (`--no-verify`); a commit hook's shows in the commit box.
      return {
        code: err.code,
        message: err.detail ? `${raw}\n${err.detail}` : raw,
        detail: null,
        action: /\bpre-push\b/.test(raw) ? 'skip-hooks' : null,
      };
    case 'GIT_ERROR':
    case 'IO_ERROR':
    case 'SSH_ERROR':
    case 'INTERNAL': {
      const hit = PATTERNS.find((p) => p.test.test(raw) || p.test.test(err.detail ?? ''));
      if (hit) return keep(hit.message, hit.action);
      return keep(raw);
    }
    case 'REFUSED':
      // Our own sentence already; offer Pull when it says to pull first, or
      // when the server's reason was a non-fast-forward.
      return keep(
        raw,
        /\bpull\b[^.]*\bfirst\b|non-?fast-?forward|fetch first/i.test(raw) ? 'pull' : null,
      );
    default:
      return keep(raw);
  }
}

function toAppError(e: unknown): AppError {
  if (e && typeof e === 'object' && 'message' in e) {
    const a = e as Partial<AppError>;
    return { code: a.code ?? 'UNKNOWN', message: String(a.message), detail: a.detail ?? null };
  }
  return { code: 'UNKNOWN', message: String(e), detail: null };
}
