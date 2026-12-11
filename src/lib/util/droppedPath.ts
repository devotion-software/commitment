/**
 * The local path of a file or folder dropped from outside the app (Finder),
 * read from the drag's file URL. Null when the drag doesn't say where it is.
 */
export function droppedPath(data: DataTransfer | null | undefined): string | null {
  if (!data) return null;
  const list = data.getData('text/uri-list') || data.getData('text/plain');
  for (const line of list.split(/\r?\n/)) {
    const url = line.trim();
    if (!url || url.startsWith('#') || !url.startsWith('file://')) continue;
    try {
      const path = decodeURIComponent(new URL(url).pathname);
      return path.length > 1 ? path.replace(/\/$/, '') : path;
    } catch {
      continue;
    }
  }
  return null;
}
