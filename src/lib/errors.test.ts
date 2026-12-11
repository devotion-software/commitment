import { describe, it, expect } from 'vitest';
import { describeError } from './errors';

describe('describeError', () => {
  it('rewords a rejected push and offers Pull', () => {
    const e = describeError({
      code: 'GIT_ERROR',
      message: 'cannot push non-fastforwardable reference',
      detail: null,
    });
    expect(e.message).toMatch(/Pull first/);
    expect(e.action).toBe('pull');
    expect(e.detail).toBe('cannot push non-fastforwardable reference');
  });

  it('offers Pull on our own "pull first" refusals, keeping their words', () => {
    const msg =
      "Someone pushed to origin/main since you last fetched. Pull (or fetch) first so their commits aren't overwritten.";
    const e = describeError({ code: 'REFUSED', message: msg, detail: null });
    expect(e).toMatchObject({ message: msg, action: 'pull', detail: null });
  });

  it('sends sign-in failures to Link account', () => {
    expect(describeError({ code: 'NO_ACCOUNT', message: 'x', detail: null }).action).toBe(
      'link-account',
    );
    expect(
      describeError({
        code: 'GIT_ERROR',
        message: 'remote authentication required but no callback set',
        detail: null,
      }).action,
    ).toBe('link-account');
  });

  it('offers Try again when the network is down, and explains a lock file', () => {
    const net = describeError({
      code: 'GIT_ERROR',
      message: 'failed to resolve address for github.com: nodename nor servname provided',
      detail: null,
    });
    expect(net.action).toBe('retry');
    const lock = describeError({
      code: 'GIT_ERROR',
      message: "failed to create locked file '/r/.git/index.lock': File exists",
      detail: null,
    });
    expect(lock.message).toMatch(/Another git process/);
  });

  it('passes other messages through, and plain values too', () => {
    expect(describeError({ code: 'REFUSED', message: 'No.', detail: null })).toMatchObject({
      message: 'No.',
      action: null,
    });
    expect(describeError('boom').message).toBe('boom');
  });
});
