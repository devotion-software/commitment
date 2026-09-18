/**
 * The theme variables surfaced in the theme editor, grouped for display.
 * Kept in sync with the token vocabulary declared in src/styles/*.css — colour
 * groups first (edited most), then typography/spacing/etc.
 */
export const VARIABLE_GROUPS: { label: string; vars: string[] }[] = [
  {
    label: 'Panels',
    vars: ['--panel-spacing', '--panel-radius', '--panel-opacity', '--app-background'],
  },
  {
    label: 'Backgrounds',
    vars: [
      '--color-bg-primary',
      '--color-bg-secondary',
      '--color-bg-tertiary',
      '--color-bg-overlay',
      '--color-bg-opaque',
      '--color-bg-hover',
      '--color-bg-active',
    ],
  },
  {
    label: 'Borders',
    vars: ['--color-border', '--color-border-strong'],
  },
  {
    label: 'Text',
    vars: [
      '--color-text-primary',
      '--color-text-secondary',
      '--color-text-muted',
      '--color-text-disabled',
      '--color-text-on-accent',
    ],
  },
  {
    label: 'Accent',
    vars: ['--color-accent', '--color-accent-hover', '--color-accent-subtle'],
  },
  {
    label: 'Status',
    vars: [
      '--color-danger',
      '--color-danger-subtle',
      '--color-warning',
      '--color-warning-subtle',
      '--color-success',
      '--color-success-subtle',
    ],
  },
  {
    label: 'Lists & Scrollbar',
    vars: [
      '--list-row-hover',
      '--list-row-selected',
      '--color-scrollbar-thumb',
      '--color-scrollbar-thumb-hover',
      '--color-scrollbar-track',
    ],
  },
  {
    label: 'Diff',
    vars: [
      '--color-diff-added-bg',
      '--color-diff-added-text',
      '--color-diff-added-gutter',
      '--color-diff-removed-bg',
      '--color-diff-removed-text',
      '--color-diff-removed-gutter',
      '--color-diff-context-text',
      '--color-diff-modified',
      '--color-diff-hunk-header-bg',
      '--color-diff-hunk-header-text',
    ],
  },
  {
    label: 'Merge Conflicts',
    vars: [
      '--color-conflict-ours-bg',
      '--color-conflict-ours-border',
      '--color-conflict-theirs-bg',
      '--color-conflict-theirs-border',
      '--color-conflict-base-bg',
      '--color-conflict-marker',
    ],
  },
  {
    label: 'Commit Graph',
    vars: [
      '--color-commit-graph-node',
      '--color-commit-graph-node-head',
      '--color-graph-line-1',
      '--color-graph-line-2',
      '--color-graph-line-3',
      '--color-graph-line-4',
      '--color-graph-line-5',
      '--color-graph-line-6',
      '--color-graph-line-7',
      '--color-graph-line-8',
    ],
  },
  {
    label: 'Refs & PR Status',
    vars: [
      '--color-ref-branch-bg',
      '--color-ref-branch-text',
      '--color-ref-remote-bg',
      '--color-ref-remote-text',
      '--color-ref-tag-bg',
      '--color-ref-tag-text',
      '--color-pr-status-success',
      '--color-pr-status-failure',
      '--color-pr-status-pending',
    ],
  },
  {
    label: 'Typography',
    vars: [
      '--font-family-ui',
      '--font-family-mono',
      '--font-size-xs',
      '--font-size-sm',
      '--font-size-md',
      '--font-size-lg',
      '--font-weight-normal',
      '--font-weight-medium',
      '--font-weight-semibold',
      '--line-height-tight',
      '--line-height-normal',
    ],
  },
  {
    label: 'Spacing',
    vars: [
      '--spacing-1',
      '--spacing-2',
      '--spacing-3',
      '--spacing-4',
      '--spacing-5',
      '--spacing-6',
      '--spacing-8',
    ],
  },
  {
    label: 'Radius',
    vars: ['--radius-xs', '--radius-sm', '--radius-md', '--radius-lg', '--radius-xl'],
  },
  {
    label: 'Shadows & Effects',
    vars: [
      '--shadow-sm',
      '--shadow-md',
      '--shadow-overlay',
      '--glass-blur',
      '--modal-backdrop-blur',
    ],
  },
];

export const ALL_THEME_VARS: string[] = VARIABLE_GROUPS.flatMap((g) => g.vars);
