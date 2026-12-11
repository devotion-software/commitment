import { describe, it, expect } from 'vitest';
import { droppedPath } from './droppedPath';

function data(types: Record<string, string>): DataTransfer {
  return { getData: (t: string) => types[t] ?? '' } as unknown as DataTransfer;
}

describe('droppedPath', () => {
  it("reads a folder's path from its file URL", () => {
    expect(droppedPath(data({ 'text/uri-list': 'file:///Users/me/My%20Code/web/' }))).toBe(
      '/Users/me/My Code/web',
    );
    expect(droppedPath(data({ 'text/uri-list': '# comment\r\nfile:///tmp/a' }))).toBe('/tmp/a');
  });

  it('is null without a file URL', () => {
    expect(droppedPath(data({ 'text/uri-list': 'https://example.com' }))).toBeNull();
    expect(droppedPath(data({}))).toBeNull();
    expect(droppedPath(null)).toBeNull();
  });
});
