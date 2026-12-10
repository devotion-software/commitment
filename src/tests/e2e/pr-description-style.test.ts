/**
 * The PR details panel scrolls as a flex column; its description is clamped
 * with overflow: hidden, which lets flex shrink it to a sliver unless it
 * opts out. jsdom can't lay it out, so check the rule itself.
 */
import { describe, it, expect } from 'vitest';
import source from '$lib/components/PullRequestsView.svelte?raw';

describe('PR description in the details panel', () => {
  it('never shrinks below its own height', () => {
    const rule = /\n {2}\.description \{([^}]*)\}/.exec(source)?.[1] ?? '';
    expect(rule).toMatch(/flex-shrink:\s*0/);
  });
});
