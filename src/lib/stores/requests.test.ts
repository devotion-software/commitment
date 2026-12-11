import { describe, it, expect, vi } from 'vitest';
import { Requests, HOLD_MS } from './requests';

describe('Requests', () => {
  it('hands a request to the view listening for it', () => {
    const r = new Requests();
    const history = vi.fn();
    const branches = vi.fn();
    r.on('history', history);
    r.on('branches', branches);
    r.send('history', 'revert');
    expect(history).toHaveBeenCalledWith('revert');
    expect(branches).not.toHaveBeenCalled();
  });

  it('stops when the view stops listening', () => {
    const r = new Requests();
    const h = vi.fn();
    const stop = r.on('commit', h);
    stop();
    r.send('commit', 'all');
    expect(h).not.toHaveBeenCalled();
  });

  it('holds one sent just before the view listens, and hands it over', async () => {
    let now = 0;
    const r = new Requests(() => now);
    r.send('branches', 'rebase-base');
    now = 50;
    const h = vi.fn();
    r.on('branches', h);
    expect(h).not.toHaveBeenCalled(); // not inside the subscribing effect
    await Promise.resolve();
    expect(h).toHaveBeenCalledWith('rebase-base');
    // Handed over once.
    r.on('branches', h);
    await Promise.resolve();
    expect(h).toHaveBeenCalledTimes(2 - 1);
  });

  it('drops one that waited too long, so a later visit never sees it', async () => {
    let now = 0;
    const r = new Requests(() => now);
    r.send('changes', 'discard-all');
    now = HOLD_MS + 1;
    const h = vi.fn();
    r.on('changes', h);
    await Promise.resolve();
    expect(h).not.toHaveBeenCalled();
  });
});
