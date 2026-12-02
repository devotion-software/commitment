# design/ — Commitment redesign handoff

| File | What it is |
|---|---|
| `SPEC.md` | The redesign spec, mapped to the existing components, stores and keymap. Start here. |
| `screens/*.html` | Source of each mockup screen, for Claude Code to read: exact layout, sizes, colours, copy and behaviour. They need the design canvas to run, so they won't render if opened directly — view them on the canvas link below. |
| `tokens/redesign-themes.css` | Graphite / Espresso / Daylight themes, accents, fonts, text size, density, corners and motion, in the repo's token names. |
| `CLAUDE.md` | Instructions Claude Code picks up when it works in this folder. |

Design canvas (owner only): https://claude.ai/artifact/U1d4geMRFqcWtSeCVfn3Ap

## Using it with Claude Code

Start a session in the repo root and work through SPEC §14 one step at a time:

```
Read design/SPEC.md and design/CLAUDE.md. Do step 1 of §14 (tokens and appearance
preferences). Show me the plan before editing.
```

then, per screen:

```
Implement SPEC §3.1–3.3 (Changes screen sections) in ChangesView.svelte, using
design/screens/changes.html as the visual reference. Run make ci when done.
```

Open questions for you to decide (also flagged in the spec): keep tabs and the
projects rail (§2), and the shortcut proposals in §13.
