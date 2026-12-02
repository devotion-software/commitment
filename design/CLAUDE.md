# Working on the redesign

- `design/SPEC.md` is the source of truth for the redesign. Read the section for
  the screen you're working on before changing UI.
- `design/screens/*.html` are mockups. Use them for layout, sizes, colours,
  copy and behaviour. They use a mockup template syntax (`{{ }}`, `<sc-for>`,
  `<sc-if>`, `class Component extends DCLogic`) — never copy it into the app.
  Translate their short CSS variables with SPEC §11.
- This is a redesign of a working app: reuse existing stores, Tauri commands,
  keybinding registry and tests. Don't rewrite git logic to match a mockup.
- Keep `src/styles/core-tokens.css` in sync with Rowmance: new tokens go in
  `variables.css` or theme files.
- Every new action is a `CommandDef` in `src/lib/keybindings/defaults.ts`;
  check SPEC §13 for chord clashes before assigning one.
- Work in the order of SPEC §14, one step per change, and run `make ci` after
  each step.
