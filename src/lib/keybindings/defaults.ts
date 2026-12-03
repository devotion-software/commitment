import type { CommandDef } from './keymap';

/**
 * The default command registry. Every binding here is user-overridable — there
 * is no hardcoded tier (plan §12). Action handlers are wired in the UI by
 * command id; this file is data only. Chords without ⌘/⌥ (the single-letter
 * view keys) only fire while you're not typing and nothing else took the key.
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
    id: 'my-pull-requests',
    label: 'My Pull Requests (every repo)',
    category: 'General',
    defaultChord: 'Mod+Shift+p',
  },
  {
    id: 'manage-accounts',
    label: 'Accounts & SSH Keys',
    category: 'General',
    defaultChord: 'Mod+Shift+a',
  },
  { id: 'cycle-theme', label: 'Cycle Theme', category: 'General', defaultChord: 'Mod+Shift+t' },
  { id: 'show-changes', label: 'Show Changes', category: 'View', defaultChord: 'c' },
  { id: 'show-history', label: 'Show History', category: 'View', defaultChord: 'h' },
  { id: 'show-branches', label: 'Show Branches', category: 'View', defaultChord: 'b' },
  { id: 'show-stashes', label: 'Show Stashes', category: 'View', defaultChord: 's' },
  { id: 'show-prs', label: 'Show Pull Requests', category: 'View', defaultChord: 'p' },
  {
    id: 'show-checks',
    label: 'Show Checks (CI runs and logs)',
    category: 'View',
    defaultChord: 'k',
  },
  {
    id: 'toggle-sidebar',
    label: 'Collapse / Expand Sidebar',
    category: 'View',
    defaultChord: 'Mod+b',
  },
  {
    id: 'toggle-details',
    label: 'Show / Hide Details',
    category: 'View',
    defaultChord: 'Mod+i',
  },
  { id: 'refresh', label: 'Refresh', category: 'View', defaultChord: 'Mod+r' },
  {
    id: 'switch-branch',
    label: 'Switch Branch…',
    category: 'Repository',
    defaultChord: 'Mod+Shift+b',
  },
  {
    id: 'open-file',
    label: 'Open File in Its App',
    category: 'Repository',
    defaultChord: 'e',
  },
  {
    id: 'switch-to-main',
    label: 'Switch to Main Branch',
    category: 'Repository',
    defaultChord: 'Mod+0',
  },
  {
    id: 'toggle-projects',
    label: 'Repos',
    category: 'View',
    defaultChord: 'r',
  },
  {
    id: 'toggle-file-list',
    label: 'Toggle File List',
    category: 'View',
    defaultChord: 'Mod+Shift+l',
  },
  {
    id: 'toggle-diff-layout',
    label: 'Toggle Unified / Split Diff',
    category: 'View',
    defaultChord: 'Mod+Shift+d',
  },
  { id: 'commit', label: 'Commit', category: 'Changes', defaultChord: 'Mod+Enter' },
  {
    id: 'commit-all',
    label: 'Stage All and Commit',
    category: 'Changes',
    defaultChord: 'Mod+Shift+Enter',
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
    id: 'fetch',
    label: 'Fetch (check for new commits)',
    category: 'Repository',
    defaultChord: 'Mod+Alt+ArrowDown',
  },
  {
    id: 'stage-all',
    label: 'Stage All',
    category: 'Changes',
    defaultChord: 'Mod+Shift+s',
  },
  {
    id: 'unstage-all',
    label: 'Unstage All',
    category: 'Changes',
    defaultChord: 'Mod+Shift+u',
  },
  {
    id: 'discard-all',
    label: 'Discard All Changes (staged and not)…',
    category: 'Changes',
    defaultChord: null,
  },
  {
    id: 'revert-commit',
    label: 'Revert Commit (adds a commit that reverses it)',
    category: 'History',
    defaultChord: 'Mod+Shift+r',
  },
  {
    id: 'undo-last-commit',
    label: 'Undo Last Commit (if not pushed: its changes come back)',
    category: 'History',
    defaultChord: 'Mod+z',
  },
  {
    id: 'copy-to-branch',
    label: 'Copy Commit to Branch…',
    category: 'History',
    defaultChord: 'Mod+Shift+k',
  },
  {
    id: 'stash-to-branch',
    label: 'Make a Branch from Stash',
    category: 'Stashes',
    defaultChord: 'Mod+Shift+n',
  },
  {
    id: 'merge-branch',
    label: 'Merge Branch into Current',
    category: 'Branches',
    defaultChord: 'Mod+Shift+m',
  },
  {
    id: 'clean-up-branches',
    label: 'Clean Up Branches (delete merged / deleted-on-remote ones)',
    category: 'Branches',
    defaultChord: null,
  },
  {
    id: 'open-pull-request',
    label: 'Open Pull Request for Branch',
    category: 'Branches',
    defaultChord: 'Mod+Shift+o',
  },
  {
    id: 'new-group',
    label: 'New Repository Group',
    category: 'Repos',
    defaultChord: 'Mod+Shift+g',
  },
  {
    id: 'move-to-group',
    label: 'Move Repository to Group',
    category: 'Repos',
    defaultChord: 'Mod+g',
  },
  {
    id: 'file-history',
    label: 'File History (the selected file in History)',
    category: 'History',
    defaultChord: 'Mod+Shift+h',
  },
  {
    id: 'copy-branch-name',
    label: 'Copy Branch Name (the selected one in Branches, else the current one)',
    category: 'Repository',
    defaultChord: 'Mod+Shift+c',
  },
  {
    id: 'copy-sha',
    label: 'Copy Commit SHA',
    category: 'History',
    defaultChord: 'Mod+c',
  },
  {
    id: 'pick-commit-account',
    label: 'Commit As…',
    category: 'Changes',
    defaultChord: 'Mod+u',
  },
  {
    id: 'stash',
    label: 'Stash for later',
    category: 'Changes',
    defaultChord: 'Mod+Alt+s',
  },
];
