import { describe, it, expect, vi, beforeEach } from 'vitest';

// Re-import after each reset so module-level $state is re-initialised.
let useToast: typeof import('./toast.svelte').useToast;

beforeEach(async () => {
  vi.resetModules();
  ({ useToast } = await import('./toast.svelte'));
});

// ── initial state ─────────────────────────────────────────────────────────────

describe('initial state', () => {
  it('starts with no toasts', () => {
    expect(useToast().toasts).toHaveLength(0);
  });
});

// ── addToast() ────────────────────────────────────────────────────────────────

describe('addToast()', () => {
  it('returns a string id', () => {
    const id = useToast().addToast('hello', 'info', 0);
    expect(typeof id).toBe('string');
    expect(id.length).toBeGreaterThan(0);
  });

  it('adds a toast with the given message and type', () => {
    const toast = useToast();
    toast.addToast('Something failed', 'error', 0);
    expect(toast.toasts).toHaveLength(1);
    expect(toast.toasts[0].message).toBe('Something failed');
    expect(toast.toasts[0].type).toBe('error');
  });

  it('defaults to type "info"', () => {
    const toast = useToast();
    toast.addToast('msg');
    expect(toast.toasts[0].type).toBe('info');
  });

  it('defaults to duration 4000', () => {
    const toast = useToast();
    toast.addToast('msg');
    expect(toast.toasts[0].duration).toBe(4000);
  });

  it('assigns each toast a unique id', () => {
    const toast = useToast();
    const id1 = toast.addToast('a', 'info', 0);
    const id2 = toast.addToast('b', 'info', 0);
    expect(id1).not.toBe(id2);
  });

  it('accumulates multiple toasts', () => {
    const toast = useToast();
    toast.addToast('one', 'info', 0);
    toast.addToast('two', 'success', 0);
    toast.addToast('three', 'warning', 0);
    expect(toast.toasts).toHaveLength(3);
  });

  it('caps at 5 toasts and drops the oldest when exceeded', () => {
    const toast = useToast();
    for (let i = 0; i < 6; i++) toast.addToast(`msg ${i}`, 'info', 0);
    expect(toast.toasts).toHaveLength(5);
    expect(toast.toasts[0].message).toBe('msg 1');
    expect(toast.toasts[4].message).toBe('msg 5');
  });

  it('auto-dismisses after the specified duration', () => {
    vi.useFakeTimers();
    const toast = useToast();
    toast.addToast('temporary', 'info', 200);
    expect(toast.toasts).toHaveLength(1);
    vi.advanceTimersByTime(200);
    expect(toast.toasts).toHaveLength(0);
    vi.useRealTimers();
  });

  it('does not auto-dismiss when duration is 0', () => {
    vi.useFakeTimers();
    const toast = useToast();
    toast.addToast('persistent', 'info', 0);
    vi.advanceTimersByTime(60_000);
    expect(toast.toasts).toHaveLength(1);
    vi.useRealTimers();
  });
});

// ── dismiss() ─────────────────────────────────────────────────────────────────

describe('dismiss()', () => {
  it('removes a toast by id', () => {
    const toast = useToast();
    const id = toast.addToast('hello', 'info', 0);
    toast.dismiss(id);
    expect(toast.toasts).toHaveLength(0);
  });

  it('only removes the toast with the matching id', () => {
    const toast = useToast();
    const id1 = toast.addToast('first', 'info', 0);
    toast.addToast('second', 'info', 0);
    toast.dismiss(id1);
    expect(toast.toasts).toHaveLength(1);
    expect(toast.toasts[0].message).toBe('second');
  });

  it('is a no-op for an unknown id', () => {
    const toast = useToast();
    toast.addToast('keep', 'info', 0);
    toast.dismiss('nonexistent-id');
    expect(toast.toasts).toHaveLength(1);
  });

  it('handles dismiss on an already-empty list', () => {
    const toast = useToast();
    expect(() => toast.dismiss('any')).not.toThrow();
    expect(toast.toasts).toHaveLength(0);
  });
});

// ── hold / release, and the latest action ─────────────────────────────────────

describe('hold() and runLatestAction()', () => {
  it('a held toast stays past its time and goes after release', () => {
    vi.useFakeTimers();
    try {
      const t = useToast();
      const id = t.addToast('Pushed', 'info', 4000);
      vi.advanceTimersByTime(3000);
      t.hold(id);
      vi.advanceTimersByTime(10_000);
      expect(t.toasts).toHaveLength(1);
      t.release(id);
      vi.advanceTimersByTime(999);
      expect(t.toasts).toHaveLength(1);
      vi.advanceTimersByTime(600);
      expect(t.toasts).toHaveLength(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('runs the newest toast that has an action, and closes it', () => {
    const t = useToast();
    const older = vi.fn();
    const newer = vi.fn();
    t.addToast('a', 'info', 0, { label: 'A', onClick: older });
    t.addToast('b', 'info', 0, { label: 'B', onClick: newer });
    t.addToast('plain', 'info', 0);
    expect(t.runLatestAction()).toBe(true);
    expect(newer).toHaveBeenCalledOnce();
    expect(older).not.toHaveBeenCalled();
    expect(t.toasts.map((x) => x.message)).toEqual(['a', 'plain']);
    t.runLatestAction();
    expect(t.runLatestAction()).toBe(false);
  });
});

// ── error() ───────────────────────────────────────────────────────────────────

describe('error()', () => {
  it('says a raw git failure plainly, keeps it until dismissed, and keeps the original for Copy', () => {
    const t = useToast();
    t.error(
      { code: 'GIT_ERROR', message: 'failed to resolve address for github.com', detail: null },
      { prefix: "Couldn't push app" },
    );
    const [toast] = t.toasts;
    expect(toast.type).toBe('error');
    expect(toast.duration).toBe(0);
    expect(toast.message).toBe(
      "Couldn't push app: Couldn’t reach the remote. Check your connection (or VPN) and try again.",
    );
    expect(toast.detail).toBe('failed to resolve address for github.com');
  });

  it('offers Try again only when given a retry and the error is worth one', () => {
    const t = useToast();
    const retry = vi.fn();
    t.error({ code: 'NETWORK_ERROR', message: 'x', detail: null }, { retry });
    expect(t.toasts[0].action?.label).toBe('Try again');
    t.runLatestAction();
    expect(retry).toHaveBeenCalledOnce();
    t.error({ code: 'REFUSED', message: 'That name is taken.', detail: null }, { retry });
    expect(t.toasts.at(-1)?.action).toBeUndefined();
    t.error(new Error('plain'));
    expect(t.toasts.at(-1)?.message).toBe('plain');
  });
});
