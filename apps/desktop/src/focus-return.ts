// Remembers the last control the user activated so a dialog can return focus
// to it even when that control becomes disabled (and loses focus) while the
// dialog opens.

let lastTrigger: HTMLElement | null = null;

export function rememberTrigger(target: EventTarget | null): void {
  if (!(target instanceof Element)) return;
  const el = target.closest<HTMLElement>(
    "button, [role='menuitem'], [role='menuitemradio']",
  );
  if (el) lastTrigger = el;
}

export function fallbackTrigger(): HTMLElement | null {
  return lastTrigger && lastTrigger.isConnected ? lastTrigger : null;
}
