<script lang="ts" module>
  export type ImageDiffMode = '2-up' | 'swipe' | 'onion' | 'difference';

  // Remembered for the session, so moving between images keeps the mode.
  const remembered = $state<{ mode: ImageDiffMode; swipe: number; onion: number }>({
    mode: '2-up',
    swipe: 50,
    onion: 50,
  });

  const MIME: Record<string, string> = {
    png: 'image/png',
    apng: 'image/apng',
    jpg: 'image/jpeg',
    jpeg: 'image/jpeg',
    jfif: 'image/jpeg',
    gif: 'image/gif',
    webp: 'image/webp',
    avif: 'image/avif',
    bmp: 'image/bmp',
    ico: 'image/x-icon',
    cur: 'image/x-icon',
    tif: 'image/tiff',
    tiff: 'image/tiff',
    heic: 'image/heic',
    heif: 'image/heif',
  };

  /** The image type for a path, or null when it isn't an image we can draw. */
  export function imageMime(path: string): string | null {
    const ext = path.split('.').pop()?.toLowerCase() ?? '';
    return MIME[ext] ?? null;
  }

  /** 1536 → "1.5 KB". */
  export function formatBytes(n: number): string {
    if (n < 1024) return `${n} B`;
    const units = ['KB', 'MB', 'GB'];
    let v = n / 1024;
    let u = 0;
    while (v >= 1024 && u < units.length - 1) {
      v /= 1024;
      u += 1;
    }
    return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[u]}`;
  }
</script>

<script lang="ts">
  import type { FileDiff } from '$lib/types';
  import { readImage } from '$lib/commands/git';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';

  let { diff, repoPath }: { diff: FileDiff; repoPath: string } = $props();

  interface Side {
    url: string;
    bytes: number;
    width: number;
    height: number;
  }

  let before = $state<Side | null>(null);
  let after = $state<Side | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);

  const MODES: { value: ImageDiffMode; label: string }[] = [
    { value: '2-up', label: '2-up' },
    { value: 'swipe', label: 'Swipe' },
    { value: 'onion', label: 'Onion skin' },
    { value: 'difference', label: 'Difference' },
  ];

  async function loadSide(
    oid: string | null,
    file: string | null,
    mime: string,
  ): Promise<Side | null> {
    if (!oid && !file) return null;
    const buf = await readImage(repoPath, oid, file);
    const url = URL.createObjectURL(new Blob([buf], { type: mime }));
    const img = new Image();
    img.src = url;
    try {
      await img.decode();
    } catch {
      URL.revokeObjectURL(url);
      throw new Error("This image couldn't be decoded.");
    }
    return { url, bytes: buf.byteLength, width: img.naturalWidth, height: img.naturalHeight };
  }

  // What to load, as a key: a reloaded diff of the same blobs (staging, a
  // refresh) reuses what's shown. A side git hasn't hashed (a working-tree
  // file) can change under the same key, so then each new diff reloads.
  const diffSerial = new WeakMap<FileDiff, number>();
  let serial = 0;
  const loadKey = $derived.by(() => {
    const d = diff;
    const stable = [d.path, d.status, d.oldOid ?? '', d.newOid ?? ''].join('\n');
    if (d.newOid || d.status === 'deleted') return stable;
    if (!diffSerial.has(d)) diffSerial.set(d, (serial += 1));
    return `${stable}\n${diffSerial.get(d)}`;
  });

  let shownPath: string | null = null;
  // Revoked when replaced (or on unmount), not when a load is superseded, so
  // the current images stay up until the next ones are ready.
  let urls: string[] = [];

  $effect(() => {
    const [path, status, oldOid, newOid] = loadKey.split('\n');
    const mime = imageMime(path) ?? 'application/octet-stream';
    let cancelled = false;
    error = null;
    if (path !== shownPath) {
      // Another file: don't leave the last one's images up meanwhile.
      before = null;
      after = null;
      loading = true;
    }
    // The old side is always a stored blob; the new side may be a working-tree
    // file git never stored, so it falls back to reading the file itself.
    const oldReq =
      status === 'new' || !oldOid ? Promise.resolve(null) : loadSide(oldOid, null, mime);
    const newReq =
      status === 'deleted' ? Promise.resolve(null) : loadSide(newOid || null, path, mime);
    Promise.allSettled([oldReq, newReq]).then(([o, n]) => {
      const made = [o, n].map((r) => (r.status === 'fulfilled' ? r.value : null));
      if (cancelled) {
        for (const s of made) if (s) URL.revokeObjectURL(s.url);
        return;
      }
      for (const u of urls) URL.revokeObjectURL(u);
      urls = made.flatMap((s) => (s ? [s.url] : []));
      before = made[0];
      after = made[1];
      shownPath = path;
      const failed = [o, n].find((r) => r.status === 'rejected') as
        PromiseRejectedResult | undefined;
      if (failed && !before && !after) {
        const e = failed.reason;
        error = e?.message ?? String(e);
      }
      loading = false;
    });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => () => {
    for (const u of urls) URL.revokeObjectURL(u);
  });

  const both = $derived(!!before && !!after);
  /** The box both images are drawn into when they're stacked. */
  const box = $derived({
    w: Math.max(before?.width ?? 1, after?.width ?? 1),
    h: Math.max(before?.height ?? 1, after?.height ?? 1),
  });

  function dims(s: Side): string {
    return `${s.width} × ${s.height} · ${formatBytes(s.bytes)}`;
  }

  /** An image's place within the stacked box, keeping their relative sizes. */
  function placed(s: Side): string {
    return `width:${(s.width / box.w) * 100}%;height:${(s.height / box.h) * 100}%`;
  }

  // Swipe: drag anywhere on the stage (or use the slider) to move the divide.
  let stageEl = $state<HTMLElement>();
  let swiping = false;
  function swipeTo(e: PointerEvent) {
    if (!stageEl) return;
    const r = stageEl.getBoundingClientRect();
    remembered.swipe = Math.min(100, Math.max(0, ((e.clientX - r.left) / r.width) * 100));
  }
  function swipeDown(e: PointerEvent) {
    if (e.button > 0) return;
    e.preventDefault();
    swiping = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    swipeTo(e);
  }
  function swipeMove(e: PointerEvent) {
    if (swiping) swipeTo(e);
  }
  function swipeUp() {
    swiping = false;
  }
</script>

<div class="image-diff">
  {#if loading}
    <div class="note"><Spinner size={14} /> Loading image…</div>
  {:else if error}
    <div class="note">Couldn't show this image: {error}</div>
  {:else if !before && !after}
    <div class="note">Binary file — no textual diff available.</div>
  {:else if !both}
    {@const s = (after ?? before)!}
    <div class="single">
      <figure class="pane" class:added={!!after} class:deleted={!after}>
        <div class="frame checker">
          <img src={s.url} alt={after ? 'Added image' : 'Deleted image'} />
        </div>
        <figcaption>
          <span class="tag">{after ? 'Added' : 'Deleted'}</span>
          <span class="dims">{dims(s)}</span>
        </figcaption>
      </figure>
    </div>
  {:else if before && after}
    <div class="toolbar">
      <SegmentedControl
        options={MODES}
        value={remembered.mode}
        onchange={(v) => (remembered.mode = v as ImageDiffMode)}
      />
    </div>

    {#if remembered.mode === '2-up'}
      <div class="two-up">
        <figure class="pane deleted">
          <div class="frame checker"><img src={before.url} alt="Before" /></div>
          <figcaption>
            <span class="tag">Before</span><span class="dims">{dims(before)}</span>
          </figcaption>
        </figure>
        <figure class="pane added">
          <div class="frame checker"><img src={after.url} alt="After" /></div>
          <figcaption>
            <span class="tag">After</span><span class="dims">{dims(after)}</span>
          </figcaption>
        </figure>
      </div>
    {:else}
      {@const mode = remembered.mode}
      <div class="stacked">
        <div
          class="stage"
          class:checker={mode !== 'difference'}
          class:swipe={mode === 'swipe'}
          class:difference={mode === 'difference'}
          style:--ratio={box.w / box.h}
          style:--box-w="{box.w}px"
          bind:this={stageEl}
          role="presentation"
          onpointerdown={mode === 'swipe' ? swipeDown : undefined}
          onpointermove={mode === 'swipe' ? swipeMove : undefined}
          onpointerup={mode === 'swipe' ? swipeUp : undefined}
          onpointercancel={mode === 'swipe' ? swipeUp : undefined}
        >
          <img
            class="layer"
            src={before.url}
            alt="Before"
            style={placed(before)}
            style:clip-path={mode === 'swipe'
              ? `inset(0 ${Math.max(0, 100 - remembered.swipe / (before.width / box.w))}% 0 0)`
              : undefined}
            draggable="false"
          />
          <img
            class="layer top"
            src={after.url}
            alt="After"
            draggable="false"
            style={placed(after)}
            style:clip-path={mode === 'swipe'
              ? `inset(0 0 0 ${remembered.swipe / (after.width / box.w)}%)`
              : undefined}
            style:opacity={mode === 'onion' ? remembered.onion / 100 : undefined}
          />
          {#if mode === 'swipe'}
            <div class="handle" style:left="{remembered.swipe}%" aria-hidden="true"></div>
          {/if}
        </div>

        {#if mode === 'swipe' || mode === 'onion'}
          <label class="slider">
            <span>Before</span>
            {#if mode === 'swipe'}
              <input
                type="range"
                min="0"
                max="100"
                step="0.5"
                aria-label="Swipe position"
                bind:value={remembered.swipe}
              />
            {:else}
              <input
                type="range"
                min="0"
                max="100"
                step="1"
                aria-label="After image opacity"
                bind:value={remembered.onion}
              />
            {/if}
            <span>After</span>
          </label>
        {:else}
          <p class="hint">Unchanged pixels are black; anything that changed shows up bright.</p>
        {/if}

        <div class="captions">
          <span><span class="tag del">Before</span> <span class="dims">{dims(before)}</span></span>
          <span><span class="tag add">After</span> <span class="dims">{dims(after)}</span></span>
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .image-diff {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--spacing-4);
    padding: var(--spacing-4);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    -webkit-user-select: none;
    user-select: none;
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2);
    color: var(--color-text-muted);
  }
  .toolbar {
    display: flex;
    justify-content: center;
  }

  /* Transparent pixels show over a checkerboard, as in image editors. */
  .checker {
    background: repeating-conic-gradient(
        var(--color-bg-tertiary) 0 25%,
        var(--color-bg-secondary) 0 50%
      )
      0 0 / 16px 16px;
  }

  .single,
  .two-up {
    display: flex;
    justify-content: center;
    align-items: flex-start;
    gap: var(--spacing-4);
    min-width: 0;
  }
  .two-up .pane {
    flex: 1 1 0;
  }
  .pane {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
    max-width: 100%;
    margin: 0;
  }
  .frame {
    display: flex;
    max-width: 100%;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
  }
  .pane.added .frame {
    border-color: var(--color-diff-added-text);
  }
  .pane.deleted .frame {
    border-color: var(--color-diff-removed-text);
  }
  .frame img {
    display: block;
    max-width: 100%;
    max-height: 60vh;
    object-fit: contain;
  }
  figcaption,
  .captions > span {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
  }
  .tag {
    font-weight: var(--font-weight-semibold);
  }
  .pane.added .tag,
  .tag.add {
    color: var(--color-diff-added-text);
  }
  .pane.deleted .tag,
  .tag.del {
    color: var(--color-diff-removed-text);
  }
  .dims {
    color: var(--color-text-muted);
    font-variant-numeric: tabular-nums;
  }

  /* ── Swipe / onion skin / difference: both images in one box ── */
  .stacked {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--spacing-3);
  }
  .stage {
    position: relative;
    /* As big as the larger image, but no wider than the panel or taller than
       60% of the window. */
    width: min(100%, var(--box-w), calc(60vh * var(--ratio)));
    aspect-ratio: var(--ratio);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    overflow: hidden;
    isolation: isolate;
  }
  .stage.swipe {
    cursor: ew-resize;
    touch-action: none;
  }
  .stage.difference {
    background: #000;
  }
  .layer {
    position: absolute;
    top: 0;
    left: 0;
    display: block;
    pointer-events: none;
  }
  .difference .layer.top {
    mix-blend-mode: difference;
  }
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: var(--color-accent);
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.25);
    pointer-events: none;
  }
  .handle::after {
    content: '';
    position: absolute;
    top: 50%;
    left: 50%;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--color-accent);
    border: 2px solid var(--color-text-on-accent);
    transform: translate(-50%, -50%);
  }
  .slider {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: min(100%, 360px);
    color: var(--color-text-muted);
  }
  .slider input {
    flex: 1;
    accent-color: var(--color-accent);
  }
  .hint {
    margin: 0;
    color: var(--color-text-muted);
  }
  .captions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--spacing-1) var(--spacing-6);
  }
</style>
