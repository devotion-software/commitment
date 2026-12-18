/**
 * Toast notification store.
 * Provides addToast() for triggering ephemeral notifications,
 * and exposes the reactive toasts array for the Toast component.
 */

import { actionLabel, describeError } from '$lib/errors';

export type ToastType = 'info' | 'success' | 'error' | 'warning';

export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface Toast {
  id: string;
  message: string;
  type: ToastType;
  duration: number;
  action?: ToastAction;
  /** The original text behind a reworded error: Copy includes it. */
  detail?: string | null;
}

const MAX_TOASTS = 5;

let toasts = $state<Toast[]>([]);

/** Each toast's timer: when it ends, and what's left while paused. */
const timers = new Map<
  string,
  { handle: ReturnType<typeof setTimeout> | null; ends: number; left: number; holds: number }
>();

function startTimer(id: string, ms: number) {
  const t = timers.get(id);
  if (!t) return;
  t.left = ms;
  t.ends = Date.now() + ms;
  t.handle = setTimeout(() => remove(id), ms);
}

function remove(id: string) {
  const t = timers.get(id);
  if (t?.handle) clearTimeout(t.handle);
  timers.delete(id);
  toasts = toasts.filter((x) => x.id !== id);
}

let _nextId = 0;
function nextId(): string {
  return String(++_nextId);
}

export function useToast() {
  const api = {
    get toasts() {
      return toasts;
    },

    addToast(
      message: string,
      type: ToastType = 'info',
      duration = 4000,
      action?: ToastAction,
      detail?: string | null,
    ): string {
      const id = nextId();
      const toast: Toast = { id, message, type, duration, action, detail };
      // The same error again replaces the one showing (it moves to the end)
      // rather than stacking copies.
      if (type === 'error')
        toasts = toasts.filter((t) => !(t.type === 'error' && t.message === message));

      // Cap at MAX_TOASTS — drop the oldest if we're over.
      if (toasts.length >= MAX_TOASTS) {
        toasts = [...toasts.slice(toasts.length - MAX_TOASTS + 1), toast];
      } else {
        toasts = [...toasts, toast];
      }

      for (const old of timers.keys())
        if (!toasts.some((t) => t.id === old)) {
          const t = timers.get(old);
          if (t?.handle) clearTimeout(t.handle);
          timers.delete(old);
        }
      if (duration > 0) {
        timers.set(id, { handle: null, ends: 0, left: duration, holds: 0 });
        startTimer(id, duration);
      }

      return id;
    },

    /** A failure, said plainly (describeError), kept until dismissed, with the
     *  original text for Copy. `prefix` names what failed ("Couldn't push
     *  app"); `retry` adds Try again when the error is one worth retrying. */
    error(e: unknown, opts: { prefix?: string; retry?: () => unknown } = {}): string {
      const err = describeError(e);
      const message = opts.prefix ? `${opts.prefix}: ${err.message}` : err.message;
      const retry = opts.retry;
      const action =
        retry && err.action === 'retry'
          ? {
              label: actionLabel('retry'),
              onClick: () => void Promise.resolve(retry()).catch(() => {}),
            }
          : undefined;
      return api.addToast(message, 'error', 0, action, err.detail);
    },

    dismiss(id: string): void {
      remove(id);
    },

    /** Hold a toast while the pointer is on it or focus is in it: its
     *  timer stops, and starts again (with what was left) on `release`. */
    hold(id: string): void {
      const t = timers.get(id);
      if (!t) return;
      t.holds += 1;
      if (t.handle) {
        clearTimeout(t.handle);
        t.handle = null;
        t.left = Math.max(0, t.ends - Date.now());
      }
    },

    release(id: string): void {
      const t = timers.get(id);
      if (!t || t.holds === 0) return;
      t.holds -= 1;
      // At least a moment to read it once let go.
      if (t.holds === 0) startTimer(id, Math.max(t.left, 1500));
    },

    /** Run the newest toast's action (its button), and close it. False when
     *  no toast showing has one. */
    runLatestAction(): boolean {
      const t = [...toasts].reverse().find((x) => x.action);
      if (!t?.action) return false;
      t.action.onClick();
      remove(t.id);
      return true;
    },
  };
  return api;
}
