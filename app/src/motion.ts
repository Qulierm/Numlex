// Short animations. CSS turns its own off in the same way.

export const isReduced = matchMedia("(prefers-reduced-motion: reduce)");

export function animate(element: Element, frames: Keyframe[], duration: number, easing = "cubic-bezier(0.2, 0.8, 0.2, 1)"): Animation | undefined {
  if (isReduced.matches) return undefined;
  return element.animate(frames, { duration, easing });
}

export const fadeIn = (element: Element, duration = 120) =>
  animate(element, [{ opacity: 0 }, { opacity: 1 }], duration);

/** Closes a dialog when it has faded out. */
export function fadeOut(dialog: HTMLDialogElement) {
  if (dialog.classList.contains("closing")) return;
  dialog.classList.add("closing");
  const fading = animate(dialog, [{ opacity: 1 }, { opacity: 0, scale: 0.985 }], 120);
  if (!fading) return dialog.close();
  fading.onfinish = () => dialog.close();
}
