import { describe, it, expect, beforeEach } from 'vitest';
import { getCommitDraft, setCommitDraft } from './commitDrafts';

describe('commit drafts', () => {
  beforeEach(() => localStorage.clear());

  it('keeps a separate draft per repository', () => {
    setCommitDraft('/a', 'Fix the thing');
    setCommitDraft('/b', 'Other repo');
    expect(getCommitDraft('/a')).toBe('Fix the thing');
    expect(getCommitDraft('/b')).toBe('Other repo');
    expect(getCommitDraft('/c')).toBe('');
  });

  it('clears the draft when the message is emptied', () => {
    setCommitDraft('/a', 'Draft');
    setCommitDraft('/a', '   ');
    expect(getCommitDraft('/a')).toBe('');
    expect(localStorage.getItem('commitment_commit_drafts')).toBe('{}');
  });

  it('survives corrupt storage', () => {
    localStorage.setItem('commitment_commit_drafts', 'not json');
    expect(getCommitDraft('/a')).toBe('');
    setCommitDraft('/a', 'New');
    expect(getCommitDraft('/a')).toBe('New');
  });
});
