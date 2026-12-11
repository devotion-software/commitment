# Commitment redesign — spec

This is the redesign of Commitment's interface. It changes **layout, wording,
visual design and some behaviour**; it does not replace the git engine, stores,
Tauri commands or features already built (M0–M11 in the README). Rebuild the UI
on top of what exists.

- Reference screens: `design/screens/*.html` — the source of the interactive
  mockups. They need the design canvas's runtime, so they don't render on their
  own; read them as source (the owner can view them on the canvas). They use a mockup template syntax (`{{ }}`, `<sc-for>`,
  `<sc-if>`, a `Component` class) — **read them for layout, sizes, colours, copy
  and behaviour; never copy that syntax into the app.** Build real Svelte 5
  components using the repo's conventions.
- Tokens: `design/tokens/redesign-themes.css`, written in the repo's existing
  vocabulary (`core-tokens.css` + `variables.css`). Where a screen file uses a
  short variable like `var(--accent-bg)`, the mapping table in §11 gives the
  repo token.
- Design canvas (owner only): https://claude.ai/artifact/U1d4geMRFqcWtSeCVfn3Ap
- When this spec and a screen file disagree, **this spec wins**. When this spec
  and existing repo conventions (stores, commands, keymap, tests, a11y) disagree,
  keep the repo convention and flag it.

---

## 1. Principles

1. **Say it plainly.** Every state is described in a short sentence a non-expert
   understands ("2 commits not on GitHub yet", "Restores cleanly onto your
   current branch"). Git terms appear only as secondary detail. See §12.
2. **Show where work is.** The Changes screen is a vertical pipeline:
   Changed ↓ Staged ↓ Committed ↓ On GitHub.
3. **Detail on demand.** Lists stay clean; detail opens in place (inline
   preview) or in a right-hand panel (⌘I). Nothing important is only in a panel.
4. **Keyboard first.** Every action is a command in the existing keymap system
   with a visible keycap next to its button. Lists move with ↑↓, act with
   Space/⏎.
5. **Calm when there's nothing to do.** Sections with no action collapse and fade
   (§3.2). Buttons that would do nothing change to the useful alternative (Pull →
   Fetch).
6. **Everything customisable.** Colour, accent, fonts, text size, density,
   corners — all tokens (§9).
7. **Smooth.** Every state change animates with one curve and four durations
   (§10); reduced motion turns it off.

---

## 2. App shell (all repo screens)

Reference: any screen file — title bar and sidebar are identical on Changes,
History, Branches, Stashes, Pull requests.

**Title bar** (height `--titlebar-height`, background `--color-bg-chrome`):
- macOS traffic lights area, then a 212px-wide spacer aligned with the sidebar.
- **Repo name** (muted) with keycap → opens Repositories (§8). `/` separator.
- **Current branch** (semibold) with keycap → existing `switch-branch` picker.
- Centred **command bar**: a button that looks like a search field, placeholder
  **"Do something..."**, keycap ⌘K → existing `CommandPalette`.
- Right: a **Show / Hide details** icon button (right-sidebar icon, filled in while
  shown; ⌘I in its tooltip) → toggles the screen's right panel.

**Sidebar** (212px, `--color-bg-chrome`, 1px right border):
- Views, each with an icon, a count and a keycap: **Changes** (file count) C, **History**
  H, **Branches** (local count) B, **Stashes** (count) S, **Pull requests**
  (count needing your attention: yours + review requested) P, **Checks**
  (CI runs, §7a) K. Repos is R.
  These single letters only fire when you're not typing and the focused list
  doesn't use the key itself.
- Current view: `--color-bg-active` background, semibold.
- ↑/↓ open each view as the cursor reaches it (the keyboard stays in the
  sidebar); ⏎ or a click opens it and moves into its list. Settings opens
  only on ⏎ or a click.
- Bottom: **Settings** ⌘,. All shortcuts (`KeyboardHelp`) is **?** from
  anywhere, the palette, or Settings › Keyboard — not a sidebar entry (it was
  one; dropped as clutter).
- Two states, toggled by ⌘B (`toggle-sidebar`) or the button at its foot:
  **full** ↔ **compact** (a 56px rail of icons; each item's name, count and key
  in its tooltip, counts as small badges). **Hidden** is a setting (Settings ›
  General › Hide Sidebar), not a third ⌘B state: with it on, views are reached
  by their keys and the palette. Remembered between launches.

Map to code: `ViewsSidebar.svelte` (views), `header/` (title bar),
`RepoView.svelte` (view switching), `KeyboardHelp`, `CommandPalette`.

**Decided — one repository per window.** No tabs and no projects rail: the
Repositories page (§8) switches repository (`stores/activeRepo.svelte.ts`).
More repositories at once means more windows: File › New Window (⌘⇧N), or
**Open in New Window** (⌘⏎) on a Repositories card. A repository is only ever
open in one window (opening it again brings that window forward), and the
windows open at quit come back at launch (`src-tauri/src/windows.rs`).

---

## 3. Changes screen (⌘1) — `screens/changes.html`

Map to code: `ChangesView.svelte`, `StatusRow.svelte`, `DiffViewer.svelte`,
`CommitDialog.svelte` (its content moves inline into the Staged section),
`stores/repo.svelte.ts`, `stores/commitDrafts.ts`, `stores/accounts.svelte.ts`.

### 3.1 Layout
- Centre column, max-width 860px, centred in the space between sidebar and the
  optional diff panel. Scrolls.
- Four **section cards** stacked vertically with a small **down arrow** (14×20
  SVG, `--color-line`) between each — no other content between cards:
  1. **Changed** — "edited, not staged yet" (warning colour)
  2. **Staged** — "going in the next commit" (accent colour)
  3. **Committed** — "not on GitHub yet"
  4. **On GitHub** — "origin/<branch>" status (success colour)
- Section header: collapse chevron · **count badge** (pill, tinted to the
  section colour) · title · muted description · right-aligned header buttons.

### 3.2 Collapse & fade
- Every section has a chevron button (rotates −90° when closed).
- **Auto:** a section with nothing to act on is **collapsed and faded** to 50%
  opacity (90% on hover/focus-within). Opened by hand, it's shown at full
  strength. Rules:
  - Changed: no unstaged changes.
  - Staged: nothing staged.
  - Committed: no unpushed commits.
  - On GitHub: nothing to pull.
- A manual open/close overrides auto until the next state-changing action
  (stage all, unstage all, commit, push, pull, fetch, branch switch), which
  returns the section to auto.
- An open-but-empty section shows one line in `--color-text-faint`, e.g.
  "Nothing left to stage. Every change is in Staged.", "Nothing staged yet. Pick
  files in Changed and press Space, or Stage all.", "Every commit is on GitHub."

### 3.3 File rows (Changed and Staged)
- Columns: status word (**Edited** warning / **New** success / **Deleted**
  danger, 58px, 11px semibold) · file name · directory (faint) · optional
  **◐ Partly staged** pill · `+N −N` (success/danger).
- Selected row: `--list-row-selected` background + 3px inset accent bar on the
  left.
- Click (or ⏎) toggles an **inline preview** under the row (first ~5 diff lines
  + "Open full diff ⇧⏎"), unless the diff panel is open, in which case the panel
  shows the file.
- **Partly staged files** appear in **both** lists. Changed shows
  "◐ Partly staged · N lines not staged"; Staged shows "◐ Partly staged · X of Y
  lines". The pill is accent-faint with an accent border and a half-filled
  circle icon.
- ⇧↑ / ⇧↓ select a range of files in one list; Space (or the header
  button, which becomes "Stage N" / "Unstage N") acts on all of them. A
  plain arrow, a click or Esc ends the range.
- Header buttons — Changed: **Stage (Space)**, **Stage all**, **Stash for
  later (⌘⌥S)** — ⌘S stays free for "save" conventions (§13). Staged: **Unstage (Space)**, **Unstage all**. Every button shows
  its keycap.

### 3.4 Diff panel (⌘I / ⇧⏎) — line & hunk staging
- Right panel, 620px, `--color-bg-tertiary`, slides in (§10).
- Header: path (dir faint, file bold, mono) · "**12 of 16 changed lines
  staged**" (accent text) · Close (Esc). Unified / split is a setting
  (Settings › Diff & editor › Diff Layout, ⌘⇧D), the same in every repo.
- Each **hunk header** row: tri-state checkbox (✓ all / – some / empty none) ·
  `@@` header text · "X of Y lines staged". No hunk buttons: the checkbox
  and S / U (listed in the key strip) stage or unstage the whole hunk.
- Each **changed line**: a 14px checkbox in the gutter (✓ when staged) · old
  line no. · new line no. · `+`/`−` · code. **Unstaged lines fade to 50%** and use
  the `*-bg-unstaged` diff colours so the reader sees exactly what will be
  committed. Context lines have no checkbox.
- Keys: ↑↓ move line, Space toggle line, ⇧-click range, S/U whole hunk. A
  shortcut strip at the bottom of the panel lists them.
- Already implemented in M3 (hunk/line staging) — restyle and rewire to this
  interaction, don't rebuild the git side.

### 3.5 Commit composer (inside the Staged card, below the files)
Built to fit a narrow column (the diff panel is often open). Two blocks:

1. **Message field** — one bordered box that holds the whole message. At rest
   it has a neutral `--color-border-strong` border (slightly stronger on
   hover); **only while focused** (`:focus-within`) does it get the accent
   border and soft 3px accent halo:
   - **Summary** on the first line: 40px tall, 14px semibold, placeholder
     "Summary (required)", live counter "28 / 72" on the right (warning colour
     over 72, not blocking; tooltip explains the limit).
   - **Description** below a hairline divider: borderless multi-line textarea
     (min ~84px, resizable). A small chevron next to the counter hides it.
   - When hidden, the box is just the summary line, with a small **down
     arrow** next to the counter (same 24px icon button as the up arrow that
     hides it; tooltip "Add a description (or press ⏎ in the summary)"). **⏎ in the summary opens/moves to the description**;
     ⌘⏎ commits from either. Message = summary + blank line + description.
2. **Footer row**, all 40px tall:
   - **Account chip** (left): avatar · name · "Work" (account type) on line 1,
     email (ellipsised) on line 2 · a lock icon (green when the commit will be
     signed, grey when not) · chevron. Tooltip: "Commit as Priya Shah
     <priya@acme.com> · Work · GitHub acme · Signed with SSH key (⌘U)". Opens
     the account **menu upwards**: heading "Commit as…", one row per linked
     account (avatar, name + email, "Type · Host org · signing", ✓ current,
     keycap 1–9), divider, "✓ Remember for <repo>", "Manage accounts… ⌘,".
   - **Add co-author** icon button (person-plus) → picker of known
     contributors, inserts `Co-authored-by:` trailers.
   - **Commit N files** primary button (right), ⌘⏎.
- **Mismatch warning** between the message field and the footer when the
  chosen account doesn't match the repo remote: "⚠ This repo's remote is
  github.com/acme. Commits from priya.dev@gmail.com won't be linked to your
  Acme profile." Uses existing M6 accounts + per-repo account selection.
- M7 secret-detection findings appear in the same slot as warning boxes with
  "Commit anyway" / "Unstage file".
- Drafts persist per repo+branch (existing `commitDrafts`).

### 3.6 Committed section
- Header: count · "Committed · not on GitHub yet" · **↑ Push N commits**
  (existing `push`).
- Rows: message (flex) · short SHA (mono, muted) · time (48px, right) ·
  `+N −N` **at the far right** (72px, right-aligned).
- Click a row → History with that commit selected.

### 3.7 On GitHub section
- Header: "On GitHub · <status>" where status is e.g. "nothing new to pull" or
  "↓ 3 to pull". The header button is **Fetch** when there is nothing to pull and
  becomes **↓ Pull N commits** when a fetch finds commits (existing `pull`).
- Expanded rows (key–value): Branch on GitHub · Latest commit there · Compared
  with main ("Up to date · 0 new commits on main" / "8 behind main") · Last
  checked.
- Label the host by the forge ("On GitHub", "On GitLab", "On Bitbucket", else
  "On <remote name>").

---

## 4. History screen (⌘2) — `screens/history.html`

Map to code: `HistoryView.svelte`, `CommitGraph.svelte`.

- The list loads 500 commits at a time: **Load older commits** at its foot
  (or ↓ off the last commit) adds the next 500, up to 20,000.
- Filter chips above the list: **This branch + main** (default) · **All
  branches** · **Only mine**. Hint: ↑↓ move · ⏎ open · F filter.
- List in a card: graph (56px) · ref pills · message · author (100px) · when
  (76px). First row is **"Uncommitted changes · N files"** (warning text, hollow
  node) when the working tree is dirty.
- Ref pills in plain words: **"You are here"** (HEAD, accent solid), local
  branch (accent faint), **"on GitHub"** for remote-tracking refs, `main`
  (warning tint), tags (dashed border).
- **Details panel** (520px, ⌘I) for the selected commit:
  - Pill: "Committed · not on GitHub yet" (accent) or "On GitHub" (success).
  - Message (16px semibold), author · date · SHA (mono).
  - "**N files changed**" with a hint "[ ] prev / next file". Each file is a
    collapsible row (chevron, status word, name + dir, `+/−`); opening it shows
    its diff inline with "Open full diff ⇧⏎" and "File history". The **first
    file opens automatically** when a commit is selected.
  - Actions as a **2×2 grid** of buttons with keycaps; the plain explanation is
    the tooltip: **Check out** (⌘O — "Look at the code as it was — your branch is
    not changed"), **Revert** ("Adds a new commit that reverses this one
    (safe)"). **Undo last commit** (⌘⌥Z) is a different thing: it takes back
    an unpushed commit, its changes returning as uncommitted ones, **Copy to branch…** (cherry-pick), **Copy SHA** (⌘C).

---

## 5. Branches screen (⌘3) — `screens/branches.html`

New view. Map to code: existing branch commands/stores, `BranchCompareDialog`.

- Toolbar: Filter (F) · chips **All · Mine · Not on GitHub · Merged · safe to
  delete · Stale > 30 days** · **New branch**.
- Column header: Branch · last commit | By | vs GitHub | vs main | Extras.
- Groups (cards): **Local branches** (current branch first, with a solid accent
  **Current** badge) and **Only on GitHub** (remote branches without a local
  copy). No separate "current branch" group.
- Row: branch name (mono) + badges (**Current**, **Merged** success, **Stale**,
  **Remote deleted** danger) / second line: "12 min ago · <last message> ·
  created 4 days ago" · committer initials (up to 3, overlapping) · **vs GitHub**
  ("✓ Up to date", "↑2 to push", "↓3 to pull", "Only on this Mac" warning,
  "Deleted on GitHub" danger, "↓ Not on this Mac") · **vs main** ("7 ahead · 42
  behind", "Same as main", "This is main") · extras: ✎N uncommitted (current
  branch only), ≡N stashes made on this branch.
- **Details panel** (380px, ⌘I) for the selected branch:
  - Name (mono) and **one plain sentence** chosen by state, e.g. "This branch
    only exists on this Mac. If you delete it or lose this computer, its 7
    commits are gone." / "GitHub deleted this branch, usually after its pull
    request was merged. You can probably delete it here too." / "Everything on
    this branch is already in main. It's safe to delete."
  - Key–value list: Last commit · Commits by · Created ("Sun 29 Nov 2026, from
    main" — **estimated** from the first commit not on its base) · On GitHub ·
    vs GitHub · vs main · Uncommitted changes ("— only the checked-out branch has
    these") · Stashes.
  - Actions depend on state: **Switch to this branch** (⏎; hint "Your 4
    uncommitted files come with you, or stash them first") · **Publish to
    GitHub** (local-only) · **Merge into <current>…** · **Push** / **Open pull
    request** (current) · **Rename…** · **Delete branch…** ("Its 2 stashes are
    kept").

---

## 6. Stashes screen (⌘4) — `screens/stashes.html`

Map to code: existing stash commands (M4).

- Toolbar chips: **All · This branch · Older than 30 days** · **Stash my N
  changed files (⌘S)**.
- List card; row: index keycap · message (semibold) · age / second line: branch
  pill (mono) · N files · `+/−` · tags: **Restores cleanly** (success), **May
  conflict in N file(s)** (danger), **Includes a new file**, **Older than 30
  days** (warning).
- Footer hints: ↑↓ pick · ⏎ Restore · ⌘⏎ Restore and delete · ⌘⌫ Delete.
- **Details panel** (400px): message, then one fit sentence in success or
  danger colour: "✓ Restores cleanly onto your current branch." / "⚠ Made on
  another branch. Restoring it here would conflict in ProductPage.tsx. Switch to
  spike/apple-pay first, or make a new branch from it." Key–value: Made · On
  branch · Based on commit · Since then ("Branch has 3 new commits") · Contains
  ("Staged + unstaged edits, 1 new file"). Files list (conflicting file marked
  "conflicts"), short diff preview, actions.
- **Conflict check** must be a dry run that never touches the working tree
  (e.g. `git merge-tree --write-tree` of the stash against HEAD, or an apply in
  a temporary worktree). Cache per stash + HEAD.
- Wording: **Restore and delete stash** (= pop), **Restore, keep stash** (=
  apply), **Switch to <branch> and restore** (stashes current changes first),
  **Make a new branch from it…** (= `stash branch`), Rename…, **Delete stash…**
  (confirm).

---

## 7. Pull requests screen (⌘5) — `screens/pull-requests.html`

Promote the existing `PrPanel` content (M8, `ForgeProvider`) to a full view.
Keep the contextual right-hand PR panel if the owner wants both.

- Toolbar: **Open · N / Merged / Closed** chips · "Synced with GitHub 1 min ago"
  · **New pull request**.
- Groups: **Yours** · **Waiting for your review** · **Other open**.
- Row: status pill (**Changes requested**, **Ready to merge**, **Needs
  review**, **Checks running**, **Has conflicts**, **Checks failing**, **Draft**)
  · title · #number / author initials · branch (mono) · checks summary ("✕ 11 of
  12 checks passed", "◐ 8 of 12 done · 4 running") · comment count · `+/−` ·
  updated (right).
- **Details panel** (470px), scrolls:
  - Status pill, "#482 · opened 2 days ago by …", title, `branch → main`,
    commits / files / `+/−` / labels.
  - **Verdict line + checklist** (the most important block): e.g. "Can't merge
    yet: 2 things to fix" then ✕ Tom Ellis asked for changes · ✕ E2E · Safari is
    failing · ◐ 1 of 2 required approvals · ✓ No conflicts with main · ✓ Up to
    date with main.
  - **Checks**: failing/running ones listed (name, failing test or progress,
    duration, Logs button); passed ones folded into one line "+ 10 more passed:
    build, lint…". **Re-run failed**. Preview-deploy links appear here.
  - **Reviewers** with state + their latest comment + time; **Request review…**.
  - **Conversations**: unresolved threads (author, `file:line`, time, text) with
    Reply (R), Go to code, Resolve; summary "2 unresolved · 4 resolved".
  - Footer: **Squash and merge** primary only when mergeable (method from repo
    settings; dropdown for merge/squash/rebase), otherwise disabled "Merge
    (blocked)" with the verdict as tooltip · **Check out** (⏎) · **Open on
    GitHub**.

---

## 7a. Checks screen (K) — no mockup

Added after the mockups: CI for the repository, on GitHub (Actions runs) or
GitLab (pipelines). Map to code: `ChecksView.svelte`, `commands/forge.ts`
(`listCiRuns`, `listCiJobs`, `getCiJobLog`, `rerunCiRun`).

- Toolbar chips: **This branch (name)** · **All branches**. Refreshes while any
  run is going.
- Row: status icon · run title · branch (mono) · who started it and why
  (push, pull request…) · started (relative, exact time in the tooltip) ·
  duration.
- **Details panel** (⌘I): the run's jobs and their steps; **Re-run failed** /
  **Re-run all**; **Open on GitHub / GitLab**. A job's log opens in the panel,
  scrolled to its first error.
- With no GitHub or GitLab remote: say why, with **Add remote…** (and **Edit
  remotes…** when there are remotes elsewhere), as Pull requests does.

---

## 8. Repositories page (⌘R in mockup) — `screens/repositories.html`

Map to code: `ProjectsHome.svelte`, `ProjectCard.svelte`, `ReadmeDialog.svelte`,
`stores/projects`, `stores/projectInfo`.

- Full-window page with title "Repositories" and "Back to <repo> (Esc)".
- Toolbar: filter field (focused on open; type to filter) · **Group by: My groups
  | Folder | None** segmented control · **Sort: Recently opened ▾** · **New
  group** · **Clone…** · **Add local folder…**.
- Groups: header = chevron · name · "N repos" · summary ("· 1 with uncommitted
  files · 1 to push · 1 to pull" or "· all clean") · rule · **··· menu**. Custom
  groups' menu: **Rename group…**, Add repos…, Show/Hide repos, Move group up /
  down, **Delete group…** (danger). Folder groups: Show in Finder, Show/Hide.
  Groups remember collapsed state. Move a repo with ⌘G or drag a card.
- Card grid (`repeat(auto-fill, minmax(400px, 1fr))`), each card:
  - Number keycap (1–9 jump), **name**, "Open now" pill for the current repo,
    path (mono), current branch pill.
  - **Status pills**: "4 uncommitted files" (warning) · "↑ 2 to push" (accent) ·
    "↓ 5 to pull" (info) · "Clean · up to date" (success) · "Both sides changed"
    / "Branch not on GitHub yet" (danger).
  - **Code**: total lines · files, a stacked language bar, legend with each
    language's line count. Use the `tokei` crate in Rust; compute in the
    background, cache by HEAD, refresh when the repo changes.
  - **Remotes**: name + URL per remote.
  - **Committers**: overlapping initials, "N committers · last commit 12 min ago
    by Priya".
  - Footer: **Open** (⏎, primary for current) · **README** (⌘.) → slide-over
    drawer rendering README.md with "Open in editor" · **Show in Finder** ·
    ··· menu.
- Footer hint bar: arrows move · 1–9 jump · ⏎ open · ⌘. README · ⌘G move to
  group · ⌥↑↓ jump between groups · "Line counts by tokei".

---

## 9. Settings › Appearance — `screens/settings-appearance.html`

Map to code: `SettingsDialog.svelte` + `settings/`, `stores/theme.svelte.ts`,
`stores/preferences.svelte.ts`. Settings becomes a full page (sections in its
own sidebar: Appearance, Keyboard shortcuts, Git, Accounts, Diff & editor,
Notifications; Done/Esc returns).

Every control **applies instantly** and is stored in preferences; the root
element gets the matching `data-*` attribute from
`tokens/redesign-themes.css`.

| Control | Options | Sets |
|---|---|---|
| Theme | Graphite (default), Espresso, Daylight, Match system (+ existing Light, Dark, High contrast) | `data-theme` |
| Accent | Blue, Violet, Green, Orange, Pink, Teal, Custom… (hex) | `data-accent` (custom: set `--accent-dark`/`--accent-light` inline) |
| Interface font | Inter, IBM Plex Sans, Space Grotesk, System — each previewed in itself | `data-ui-font` |
| Code font | JetBrains Mono, IBM Plex Mono, Fira Code, System mono | `data-code-font` |
| Code ligatures | on / off | `data-ligatures` |
| Text size | Small, Medium, Large | `data-text-size` |
| Density | Compact, Cozy, Roomy | `data-density` |
| Corners | Sharp, Soft, Round | `data-corners` |
| Every colour | list of the main tokens with swatches; edit any one to override it on top of the theme | inline custom properties, saved to the user theme |

- Buttons: **Edit theme file** (`theme.json` / the existing
  `~/.config/commitment/themes/*.css` mechanism), **Import…**, **Export…**,
  **Reset to defaults**.
- Right column: sticky **live preview** (a mini Changes card with file rows, a
  diff, the commit box and the status pills) so colour choices can be judged on
  real content.
- Bundle the fonts (Inter, IBM Plex Sans/Mono, Space Grotesk, JetBrains Mono,
  Fira Code) with the app — no network font loading.

---

## 10. Motion

One curve (`--ease-out: cubic-bezier(.2,.8,.2,1)`), four durations:

| What | Duration | Effect |
|---|---|---|
| State changes: colour, background, border, opacity, selection, chevron rotation, unstaged-line fade | 160ms | transition |
| Hover (buttons, rows, sidebar) | 160ms | background/border; buttons scale to 0.97 while pressed |
| Things unfolding: inline diff preview, History file diff, collapsible section body, repo group, warning boxes | 200ms | fade in + 4px slide down |
| Side panels (diff, details, views sidebar, README drawer) | 260ms | in and out: width grows from / shrinks to 0 (neighbours make room smoothly), fade + 24px slide from the outer edge |
| Switching views | 260ms | main content fades in + 6px rise |
| Menus / popovers (account menu, group ··· menu) | 140ms | fade + scale 0.96 → 1 from the anchor corner |
| Overlay scrim | 200ms | fade |

Everything that unfolds, pops or slides in also goes out the same way
(reversed): collapsing a section folds its body, closing a menu shrinks it,
a dismissed toast slides away, a dialog's scrim fades. Unfolding things
animate their height so what's below moves smoothly. The Svelte transitions
live in `src/lib/util/motion.ts` and read the duration tokens.

`prefers-reduced-motion: reduce` (and the existing reduced-motion setting) sets
all durations to 0. Existing `--transition-panel` may stay for resizable panels.

---

## 11. Token mapping (mockup short names → repo tokens)

The screen files use short names. Translate when reading them:

| Mockup | Repo token |
|---|---|
| `--bg` | `--color-bg-opaque` |
| `--chrome` | `--color-bg-chrome` (NEW) |
| `--surface` | `--color-bg-card` (NEW) / `--color-bg-primary` |
| `--surface-2` | `--color-bg-secondary` |
| `--surface-3` | `--color-diff-hunk-header-bg` |
| `--sunken` | `--color-bg-tertiary` |
| `--input` | `--color-bg-input` (NEW) |
| `--control` | `--color-bg-control` (NEW) |
| `--hover` / `--row-hover` | `--color-bg-hover` / `--color-bg-row-hover` (NEW) |
| `--nav-active` | `--color-bg-active` |
| `--border` / `--card-border` / `--control-border` / `--kbd-border` | `--color-border` / `--color-border-card` / `--color-border-strong` / `--color-border-kbd` |
| `--divider` / `--line` | `--color-divider` / `--color-line` (NEW) |
| `--text`, `--text-2`, `--text-3`, `--muted`, `--faint`, `--gutter` | `--color-text-primary`, `-secondary`, `-tertiary` (NEW), `-muted`, `-faint` (NEW), `-disabled` |
| `--accent`, `--accent-text`, `--accent-bg`, `--accent-bg-2`, `--accent-bg-strong`, `--accent-border`, `--on-accent` | `--color-accent`, `--color-accent-text`, `--color-accent-subtle`, `--color-accent-faint`, `--color-accent-strong`, `--color-accent-border`, `--color-text-on-accent` |
| `--add`, `--add-bg`, `--add-text`, `--add-bg-dim` | `--color-success`, `--color-diff-added-bg`, `--color-diff-added-text`, `--color-diff-added-bg-unstaged` |
| `--del`, `--del-bg`, `--del-text`, `--del-bg-dim`, `--del-strong` | `--color-danger`, `--color-diff-removed-bg`, `--color-diff-removed-text`, `--color-diff-removed-bg-unstaged`, `--color-danger-text` |
| `--warn`, `--warn-bg`, `--warn-text`, `--warn-border` | `--color-warning`, `--color-warning-subtle`, `--color-warning-text`, `--color-warning-border` |
| `--ok-bg`, `--ok-text` | `--color-success-subtle`, `--color-success-text` |
| `--pull-bg`, `--pull-text` | `--color-info-subtle`, `--color-info` |
| `calc(Npx*var(--sp))` | nearest `--spacing-*` / `--row-height` / `--control-height*` |
| `calc(Npx*var(--fs))` | nearest `--font-size-*` |
| `calc(Npx*var(--r))` | nearest `--radius-*` |
| `--font-ui` / `--font-mono` | `--font-family-ui` / `--font-family-mono` |

Keep `core-tokens.css` identical to Rowmance: add NEW tokens to
`variables.css`, not to core.

---

## 12. Wording

| Git term | Say |
|---|---|
| HEAD | You are here / Current |
| working tree changes | Changed · edited, not staged yet |
| index | Staged · going in the next commit |
| ahead of upstream | N commits not on GitHub yet / ↑N to push |
| behind upstream | ↓N to pull |
| diverged | Both sides changed |
| remote-tracking ref | on GitHub |
| upstream gone | Deleted on GitHub |
| no upstream | Only on this Mac / Branch not on GitHub yet |
| revert | Revert (adds a new commit that reverses it) |
| reset --soft HEAD~1 | Undo last commit (its changes come back; only if not pushed) |
| cherry-pick | Copy to branch… |
| checkout <sha> | Check out (look at the code as it was) |
| stash push | Stash for later |
| stash apply / pop | Restore, keep stash / Restore and delete stash |
| stash branch | Make a new branch from it… |
| fetch | Fetch (check GitHub for new commits) |

Use "GitHub" / "GitLab" / "Bitbucket" from the remote's forge, falling back to
the remote name. Use "this Mac" on macOS, "this computer" elsewhere.

---

## 13. Keyboard shortcuts

`src/lib/keybindings/defaults.ts` is the source of truth; every new action
becomes a `CommandDef` (remappable, shown in the palette). The mockups were
drawn before checking the existing keymap, so **some chords clash**. Proposed
resolution:

| Action (mockup chord) | Existing | Proposal |
|---|---|---|
| Changes ⌘1 … Pull requests ⌘5 | — | owner's call: single letters C H B S P (menu keeps ⌘1–⌘5) |
| Repositories (⌘R) | ⌘R = Refresh | Repos is R (`toggle-projects`); keep ⌘R = Refresh |
| Branch picker (⌘B) | ⌘B = side panel; ⌘⇧B = switch branch | keep existing ⌘⇧B; show ⌘⇧B on the title-bar branch |
| Show/hide details (⌘I) | — | add `toggle-details` ⌘I |
| Push (⌘P) / Pull (⌘⇧P) | ⌘↑ push, ⌘↓ fetch+pull, ⌘⇧P PR panel | keep existing; show ⌘↑ / ⌘↓ in buttons |
| Fetch only (⌘⇧F) | ⌘⇧F = single panel mode | add `fetch` ⌘⌥↓ |
| Commit (⌘↵) | ⌘C = Commit… | composer commits with ⌘⏎; recommend rebinding `commit` (focus composer) off ⌘C, which clashes with Copy |
| Stage all ⌘A / Unstage all ⌘⇧A | ⌘⇧A = accounts | Stage all ⌘⇧S, Unstage all ⌘⇧U, each shown on its button |
| Stash all (⌘S) | — | add `stash` ⌘⌥S (⌘S reserved for "save" conventions) — owner's call |
| Toggle description | ⌘⇧D = unified/split diff | no chord; ⏎ in summary opens the description |
| Split diff (⌘\\) | ⌘⇧D | keep ⌘⇧D |
| Commit-as account (⌘U) | — | add `pick-commit-account` ⌘U |
| Check out commit (⌘O) | ⌘O = Open repository | context-only in History details: ⏎ |
| Merge branch (⌘M) | — | avoid (macOS Minimize); use ⌘⇧M |
| README (⌘.) | — | ⌘. cancels on macOS; use Space (Quick Look style) |
| New group ⌘⇧G, move to group ⌘G, jump 1–9, ⌥↑↓ groups | — | add (scoped to Repositories) |
| Line/hunk staging: Space, S, U, ↑↓ | M3 | keep, scoped to the diff panel |
| New window (⌘⇧N) | ⌘⇧N = make a branch from stash | **Decided:** ⌘⇧N = `new-window` (as in Finder and browsers); `stash-to-branch` moves to ⌘⌥N |
| Open in new window (Repositories) | — | ⌘⏎ on a card, and in its menu |

Scope single-letter keys (S, U, R, F, H) to the focused list/panel so they
never fire while typing.

Settings › Keyboard Shortcuts has two switches: **Show Shortcuts on Buttons**
(off hides button keycaps; the palette and the shortcut list keep theirs) and
**Keyboard Only** (hides every button whose action has a key; the keys still
work).

---

## 14. Suggested build order

Each step: implement, run `make ci`, commit.

1. Tokens: add `redesign-themes.css` (split into `themes/graphite.css`,
   `themes/espresso.css`, `themes/daylight.css` + the appearance attributes),
   NEW tokens in `variables.css`, preferences for accent / fonts / text size /
   density / corners. Default theme Graphite.
2. Shell: title bar, sidebar (5 views + Settings + shortcuts), command bar,
   ⌘I details toggle, new view commands.
3. Changes: section cards + arrows + counts, collapse/fade, file rows, partial
   staging pills, inline preview.
4. Changes: diff panel restyle with line/hunk checkboxes.
5. Changes: inline commit composer (account picker, summary/description,
   co-author, secret findings), Committed list, On GitHub card with
   Fetch/Pull.
6. History: filters, ref wording, details panel with per-file diffs, action
   grid.
7. Branches view.
8. Stashes view (+ dry-run conflict check in Rust).
9. Pull requests view.
10. Repositories page (+ tokei, grouping).
11. Settings › Appearance page.
12. Motion pass + reduced motion; accessibility pass (labels, focus order,
    contrast in all three themes × six accents).
