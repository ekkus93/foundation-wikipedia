import { useEffect, useRef } from "react";

/** REM-016.3: keyboard focus helpers. A control that is removed or disabled
 * while focused would otherwise leave focus on the page body, where the next
 * Tab starts from the top and a dialog no longer hears Escape. */

interface Focusable { isConnected: boolean; disabled?: boolean }

/** Where focus should go after a view changed, or null to leave it alone.
 * `last` is the control last focused inside the view `home`; `parked` says
 * focus is on `home` because this put it there. */
export function rescueTarget<T extends Focusable>({ last, active, body, home, parked }: {
  last: T | null; active: unknown; body: unknown; home: T; parked: boolean;
}): T | null {
  if (!last) return null;
  const usable = last.isConnected && !last.disabled;
  if (parked && active === home) return usable ? last : null;
  if (usable) return null;
  return active === null || active === body || active === last ? home : null;
}

/** A ref for a view (a stable function, so it is attached once): focus stays
 * inside it when its controls are replaced or disabled, and returns to a
 * control that is enabled again. Nested views look after their own. */
export function keepFocus(home: HTMLElement | null): (() => void) | undefined {
  if (!home) return undefined;
  home.dataset.focusHome = "";
  if (!home.hasAttribute("tabindex")) home.tabIndex = -1;
  let last: HTMLElement | null = null;
  let parked = false;
  const onFocus = (event: Event) => {
    const target = event.target as HTMLElement;
    if (target === home) return;
    parked = false;
    last = target.closest("[data-focus-home]") === home ? target : null;
  };
  // A click elsewhere is the user's choice; do not pull focus back.
  const onPointer = () => { parked = false; last = null; };
  const check = () => {
    const to = rescueTarget<HTMLElement & { disabled?: boolean }>({
      last, active: document.activeElement, body: document.body, home, parked,
    });
    if (!to) return;
    parked = to === home;
    to.focus({ preventScroll: true });
  };
  const observer = new MutationObserver(check);
  observer.observe(home, { subtree: true, childList: true, attributes: true, attributeFilter: ["disabled"] });
  document.addEventListener("focusin", onFocus);
  document.addEventListener("pointerdown", onPointer);
  return () => {
    observer.disconnect();
    document.removeEventListener("focusin", onFocus);
    document.removeEventListener("pointerdown", onPointer);
  };
}

/** A ref that moves focus to a dialog or review when it appears. */
export function focusOnMount(element: HTMLElement | null): void {
  if (!element) return;
  if (!element.hasAttribute("tabindex")) element.tabIndex = -1;
  element.focus();
}

/** Keep Tab inside a modal dialog. */
export function trapTab(event: { key: string; shiftKey: boolean; preventDefault: () => void }, dialog: HTMLElement | null): void {
  if (event.key !== "Tab" || !dialog) return;
  const items = [...dialog.querySelectorAll<HTMLElement>("button:not([disabled]), input:not([disabled]), [href]")];
  if (items.length === 0) return;
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement;
  if (event.shiftKey && (active === first || active === dialog)) { event.preventDefault(); last.focus(); }
  else if (!event.shiftKey && active === last) { event.preventDefault(); first.focus(); }
}

/** Key handler for a confirmation or review: Escape means Cancel. The key
 * goes no further, so a surrounding window does not close as well. */
export function escapeCancels(cancel: () => void, disabled = false) {
  return (event: { key: string; preventDefault: () => void; stopPropagation: () => void }) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    if (!disabled) cancel();
  };
}

/** Whether focus was dropped: on nothing, the page or a surrounding view. */
export function focusIsAdrift(active: unknown, body: unknown): boolean {
  return !active || active === body || (active as HTMLElement).dataset?.focusHome !== undefined;
}

/** When a confirmation or review closes, give focus back to what opened it,
 * once `ready` (its buttons are enabled again). Focus the user has since put
 * elsewhere stays there. */
export function useReturnFocus(open: boolean, opener: { current: HTMLElement | null }, ready = true): void {
  const wasOpen = useRef(false);
  useEffect(() => {
    if (open) wasOpen.current = true;
    else if (wasOpen.current && ready) {
      wasOpen.current = false;
      if (focusIsAdrift(document.activeElement, document.body)) opener.current?.focus();
    }
  }, [open, ready]);
}
