/**
 * One action set per kind of object (a commit, a stash, a pull request…):
 * its view builds the list once, and the same list draws the object's
 * context menu (ObjectActionsMenu) and, for the selected one, the command
 * palette's "Selected" items. The details panel's buttons call the same
 * functions.
 */

export interface ObjectAction {
  /** Stable within its kind (`restore-delete`), for the palette and tests. */
  id: string;
  label: string;
  run: () => unknown;
  disabled?: boolean;
  danger?: boolean;
  /** The key that does it in its view, as a raw chord. */
  shortcut?: string | null;
  /** Starts a new group: a menu draws a line before it. */
  sep?: boolean;
}

/** What the open view has selected, and what can be done with it. */
export interface SelectionActions {
  /** "Stash", "Pull request", "Commit". */
  kind: string;
  /** Its name, as the palette shows it ("Fix the cart", "#42 Fix the cart"). */
  name: string;
  actions: ObjectAction[];
}

/** Keep `actions` minus the ones left out (`null`/`false`), for building a
 *  list with conditions inline. */
export function actionList(actions: (ObjectAction | null | false | undefined)[]): ObjectAction[] {
  return actions.filter((a): a is ObjectAction => !!a);
}
