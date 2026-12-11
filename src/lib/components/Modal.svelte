<!--
  Modal — a dialog over the page. It takes the keyboard while it's open: focus
  moves into it (an autofocus field, else its main button, else the first
  control), Tab stays inside, Esc cancels (as a backdrop click does) and Enter
  presses its main button — the one marked `data-modal-confirm`, else the
  primary / danger one — wherever the focus is, as Return does in a Mac dialog
  (Space presses the focused button). Only a control that uses Enter itself (a
  text area, a list, a dropdown) keeps it, unless ⌘ is held; and nothing
  happens if something inside handled the key already. Keys never reach the
  page behind it.

  The main button shows ↵ and the cancel button (marked `data-modal-cancel`,
  else the one saying Cancel / Close / Not now) esc, unless it shows a key of
  its own.

  A dialog whose main button is a danger one (Delete, Discard, Force push) is
  the exception, as on a Mac: focus starts on Cancel, plain Return doesn't
  confirm (it presses the focused button, so Cancel) and ⌘⏎ does — the main
  button shows ⌘↵. Space on the danger button presses it too. A typed
  confirmation (an autofocused field) is deliberate enough: Return there
  confirms once it matches.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { fade } from '$lib/util/motion';
  import { portal } from '$lib/actions/portal';
  import { restoreFocus } from '$lib/actions/restoreFocus';

  interface Props {
    zindex?: number;
    label?: string;
    onbackdropclick?: () => void;
    children: import('svelte').Snippet;
  }

  const { zindex = 300, label, onbackdropclick, children }: Props = $props();

  let mousedownOnBackdrop = false;
  let node = $state<HTMLDivElement>();

  const FOCUSABLE =
    'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
  const CONFIRM = [
    '[data-modal-confirm]',
    '.btn--primary',
    '.btn--danger',
    'button.primary',
    '.btn.primary',
    'button.danger',
  ];

  const visible = (el: HTMLElement) => !el.closest('[hidden], [inert]');
  function focusables(): HTMLElement[] {
    return Array.from(node?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? []).filter(visible);
  }
  /** The dialog's main button, when it has one that can be pressed. */
  function confirmButton(): HTMLButtonElement | null {
    for (const sel of CONFIRM) {
      const all = Array.from(node?.querySelectorAll<HTMLButtonElement>(sel) ?? []).filter(
        (b) => b instanceof HTMLButtonElement && visible(b),
      );
      // The last is the footer's (a dialog's own content comes first).
      const b = all.at(-1);
      if (b) return b.disabled ? null : b;
    }
    return null;
  }

  const DANGER = '.btn--danger, button.danger, .btn.danger, [data-modal-danger]';
  /** The main button destroys something: it takes ⌘⏎, and Cancel the focus. */
  function isDanger(b: HTMLElement | null): boolean {
    return !!b?.matches(DANGER);
  }
  /** The main button, enabled or not (to tell a danger dialog by it). */
  function mainButton(): HTMLButtonElement | null {
    for (const sel of CONFIRM) {
      const b = Array.from(node?.querySelectorAll<HTMLButtonElement>(sel) ?? [])
        .filter((x) => x instanceof HTMLButtonElement && visible(x))
        .at(-1);
      if (b) return b;
    }
    return null;
  }

  onMount(() => {
    // After the dialog's content has rendered (and any autofocus has run).
    const id = requestAnimationFrame(() => {
      if (!node || node.contains(document.activeElement)) return;
      const target =
        node.querySelector<HTMLElement>('[autofocus], [data-autofocus]') ??
        (isDanger(mainButton()) ? cancelButton() : null) ??
        confirmButton() ??
        focusables()[0] ??
        node;
      target.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(id);
  });

  /** Keys that would be typed or chosen inside the control, not "confirm".
   *  A plain button doesn't: Return is the dialog's main button, as on a Mac
   *  (Space presses the focused one) — so Enter on a focused Cancel no longer
   *  cancels. */
  function ownsEnter(el: HTMLElement): boolean {
    return (
      el instanceof HTMLTextAreaElement ||
      el instanceof HTMLSelectElement ||
      el instanceof HTMLAnchorElement ||
      el.isContentEditable ||
      el.hasAttribute('aria-haspopup') ||
      !!el.closest(
        '[role="listbox"], [role="combobox"], [role="menu"], [role="option"], [role="tablist"]',
      )
    );
  }

  // ── Key hints on the main and cancel buttons ───────────────────────────────
  const CANCEL_WORDS = /^(cancel|close|not now|keep editing)$/i;
  /** Shows a key of its own already (an ActionButton's chord). */
  const hasKey = (b: HTMLElement) => !!b.querySelector('.kbd, kbd');
  function cancelButton(): HTMLButtonElement | null {
    const all = Array.from(node?.querySelectorAll<HTMLButtonElement>('button') ?? []).filter(
      visible,
    );
    return (
      all.find((b) => b.hasAttribute('data-modal-cancel')) ??
      all.find((b) => CANCEL_WORDS.test(b.textContent?.trim() ?? '')) ??
      null
    );
  }
  function markKeys() {
    if (!node) return;
    const want = new Map<HTMLElement, string>();
    const confirm = confirmButton();
    if (confirm && !hasKey(confirm)) want.set(confirm, isDanger(confirm) ? '⌘↵' : '↵');
    const cancel = onbackdropclick ? cancelButton() : null;
    if (cancel && cancel !== confirm && !hasKey(cancel)) want.set(cancel, 'esc');
    for (const el of node.querySelectorAll<HTMLElement>('[data-modal-key]')) {
      if (!want.has(el)) el.removeAttribute('data-modal-key');
    }
    for (const [el, key] of want) {
      if (el.getAttribute('data-modal-key') !== key) el.setAttribute('data-modal-key', key);
    }
  }
  onMount(() => {
    markKeys();
    // Buttons come and go (and get enabled) as the dialog changes.
    const observer = new MutationObserver(markKeys);
    if (node) {
      observer.observe(node, {
        subtree: true,
        childList: true,
        attributes: true,
        attributeFilter: ['disabled', 'class', 'hidden'],
      });
    }
    return () => observer.disconnect();
  });

  function onKeydown(e: KeyboardEvent) {
    // Whatever happens here, the page behind (its lists, its single-key
    // shortcuts) doesn't hear keys meant for the dialog.
    e.stopPropagation();
    // Handled inside already (say, a field's own Enter or a dropdown's Esc).
    if (e.defaultPrevented) return;
    const target = e.target as HTMLElement;
    if (e.key === 'Escape') {
      if (!onbackdropclick) return;
      e.preventDefault();
      onbackdropclick();
    } else if (e.key === 'Enter' && !e.shiftKey && !e.altKey && !e.isComposing) {
      const command = e.metaKey || e.ctrlKey;
      if (ownsEnter(target) && !command) return;
      const button = confirmButton();
      if (isDanger(mainButton()) && !command) {
        // Plain Return in a danger dialog: a typed confirmation confirms; a
        // focused button other than the danger one (Cancel) presses itself;
        // nothing else does anything.
        const typed = target instanceof HTMLInputElement && target.type !== 'checkbox';
        if (typed && button) {
          e.preventDefault();
          button.click();
        } else if (!(target instanceof HTMLButtonElement) || isDanger(target)) {
          e.preventDefault();
        }
        return;
      }
      if (!button) return;
      e.preventDefault();
      button.click();
    } else if (e.key === 'Tab') {
      // Keep Tab inside the dialog.
      const list = focusables();
      if (!list.length) return;
      const first = list[0];
      const last = list[list.length - 1];
      const at = document.activeElement;
      if (e.shiftKey && (at === first || !node?.contains(at))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (at === last || !node?.contains(at))) {
        e.preventDefault();
        first.focus();
      }
    }
  }
</script>

<div
  class="modal-backdrop motion-fade"
  out:fade|global
  style="z-index: {zindex}"
  role="dialog"
  aria-modal="true"
  aria-label={label}
  tabindex="-1"
  onmousedown={(e) => {
    mousedownOnBackdrop = e.target === e.currentTarget;
  }}
  onclick={(e) => {
    if (e.target === e.currentTarget && mousedownOnBackdrop) onbackdropclick?.();
  }}
  onkeydown={onKeydown}
  bind:this={node}
  use:portal
  use:restoreFocus
>
  {@render children()}
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.45);
    -webkit-backdrop-filter: blur(var(--modal-backdrop-blur, 4px));
    backdrop-filter: blur(var(--modal-backdrop-blur, 4px));
    display: flex;
    align-items: center;
    justify-content: center;
  }
</style>
