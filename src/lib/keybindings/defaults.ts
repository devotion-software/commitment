import type { CommandDef } from './keymap';

/**
 * The default command registry. Every binding here is user-overridable — there
 * is no hardcoded tier (plan §12). Action handlers are wired in the UI by
 * command id; this file is data only.
 */
export const COMMANDS: CommandDef[] = [
  {
    id: 'command-palette',
    label: 'Command Palette',
    category: 'General',
    defaultChord: 'Mod+k',
  },
  { id: 'open-repo', label: 'Open Repository', category: 'General', defaultChord: 'Mod+o' },
  { id: 'open-settings', label: 'Settings', category: 'General', defaultChord: 'Mod+,' },
  {
    id: 'manage-accounts',
    label: 'Accounts & SSH Keys',
    category: 'General',
    defaultChord: 'Mod+Shift+a',
  },
  { id: 'cycle-theme', label: 'Cycle Theme', category: 'General', defaultChord: 'Mod+Shift+t' },
  { id: 'next-tab', label: 'Next Tab', category: 'Tabs', defaultChord: 'Mod+Alt+ArrowRight' },
  {
    id: 'prev-tab',
    label: 'Previous Tab',
    category: 'Tabs',
    defaultChord: 'Mod+Alt+ArrowLeft',
  },
  { id: 'close-tab', label: 'Close Tab', category: 'Tabs', defaultChord: 'Mod+w' },
  { id: 'show-changes', label: 'Show Changes', category: 'View', defaultChord: 'Mod+1' },
  { id: 'show-history', label: 'Show History', category: 'View', defaultChord: 'Mod+2' },
  { id: 'refresh', label: 'Refresh', category: 'View', defaultChord: 'Mod+r' },
  {
    id: 'switch-branch',
    label: 'Switch Branch…',
    category: 'Repository',
    defaultChord: 'Mod+Shift+b',
  },
  {
    id: 'toggle-projects',
    label: 'Cycle Projects Panel (expanded / compact / hidden)',
    category: 'View',
    defaultChord: 'Mod+Shift+e',
  },
  { id: 'toggle-sidebar', label: 'Toggle Side Panel', category: 'View', defaultChord: 'Mod+b' },
  {
    id: 'toggle-file-list',
    label: 'Toggle File List',
    category: 'View',
    defaultChord: 'Mod+Shift+l',
  },
  {
    id: 'toggle-pr-panel',
    label: 'Show / Hide Pull Requests',
    category: 'View',
    defaultChord: 'Mod+Shift+p',
  },
  {
    id: 'toggle-diff-layout',
    label: 'Toggle Unified / Split Diff',
    category: 'View',
    defaultChord: 'Mod+Shift+d',
  },
  {
    id: 'toggle-single-panel',
    label: 'Single Panel Mode',
    category: 'View',
    defaultChord: 'Mod+Shift+f',
  },
  { id: 'commit', label: 'Commit…', category: 'Changes', defaultChord: 'Mod+c' },
  {
    id: 'commit-all',
    label: 'Stage All and Commit…',
    category: 'Changes',
    defaultChord: 'Mod+Shift+c',
  },
  { id: 'push', label: 'Push', category: 'Repository', defaultChord: 'Mod+ArrowUp' },
  {
    id: 'force-push',
    label: 'Force Push…',
    category: 'Repository',
    defaultChord: 'Mod+Shift+ArrowUp',
  },
  { id: 'pull', label: 'Fetch and Pull', category: 'Repository', defaultChord: 'Mod+ArrowDown' },
  {
    id: 'stage-all',
    label: 'Stage All / Unstage All',
    category: 'Changes',
    defaultChord: 'Mod+Shift+s',
  },
];
