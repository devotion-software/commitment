import { open as openShell } from '@tauri-apps/plugin-shell';
import { useToast } from '$lib/stores/toast.svelte';

/** Copy `text` to the clipboard and toast a short confirmation. */
export async function copyText(text: string, message = 'Copied to clipboard'): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    useToast().addToast(message, 'success', 1800);
  } catch {
    useToast().addToast('Copy failed', 'error');
  }
}

/** Reveal a path in the OS file manager (Finder/Explorer) via the default opener. */
export async function revealPath(path: string): Promise<void> {
  try {
    await openShell(path);
  } catch {
    useToast().addToast('Could not open path', 'error');
  }
}

/** Open a web page in the user's browser. */
export async function openExternal(url: string): Promise<void> {
  try {
    await openShell(url);
  } catch {
    useToast().addToast('Could not open the browser', 'error');
  }
}
