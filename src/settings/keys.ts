// Window shortcuts of Settings: Esc and Ctrl+W close it (S14). Pure rules plus
// a DOM reader, so the decision is testable without a window.

export interface KeyState {
  /** A hotkey field is capturing the next keys. */
  capturing: boolean;
  /** A dialog, menu or list popup is open and owns Esc. */
  overlay: boolean;
  /** The key landed in a text editor (anything but the sidebar search). */
  editing: boolean;
  /** Text in the sidebar search; Esc clears it before it closes the window. */
  searchText: string;
}

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  defaultPrevented: boolean;
}

export function settingsKeyAction(e: KeyLike, st: KeyState): "close" | null {
  if (e.defaultPrevented || st.capturing) return null;
  if (e.key.toLowerCase() === "w" && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) return "close";
  if (e.key !== "Escape" || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return null;
  if (st.overlay || st.editing || st.searchText.trim() !== "") return null;
  return "close";
}

const OVERLAY = '[role="dialog"], [aria-modal="true"], [role="menu"], [role="listbox"]';

const isEditable = (el: Element | null) => !!el && (el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement || el instanceof HTMLInputElement || !!(el as HTMLElement).isContentEditable);

export function readKeyState(root: ParentNode, target: Element | null, search: HTMLInputElement | null): KeyState {
  return {
    capturing: !!root.querySelector(".hotkey__field.is-editing"),
    overlay: !!root.querySelector(OVERLAY),
    editing: isEditable(target) && target !== search,
    searchText: search?.value ?? "",
  };
}
