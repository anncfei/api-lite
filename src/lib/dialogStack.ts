interface DialogLayer {
  token: symbol;
  panel: HTMLElement | null;
}

const dialogLayers: DialogLayer[] = [];
const listeners = new Set<() => void>();
let savedBodyOverflow: string | null = null;
let bodyLocked = false;
const Z_INDEX_BASE = 50;
const Z_INDEX_STEP = 10;

function notify() {
  for (const listener of listeners) listener();
}

function lockBodyScroll() {
  if (bodyLocked || typeof document === "undefined") return;
  savedBodyOverflow = document.body.style.overflow;
  document.body.style.overflow = "hidden";
  bodyLocked = true;
}

function unlockBodyScroll() {
  if (!bodyLocked || typeof document === "undefined") return;
  document.body.style.overflow = savedBodyOverflow ?? "";
  savedBodyOverflow = null;
  bodyLocked = false;
}

export function subscribeDialogLayers(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function pushDialogLayer(token: symbol, panel: HTMLElement | null = null): () => void {
  dialogLayers.push({ token, panel });
  lockBodyScroll();
  notify();
  let disposed = false;
  return () => {
    if (disposed) return;
    disposed = true;
    const index = dialogLayers.findIndex((layer) => layer.token === token);
    if (index >= 0) dialogLayers.splice(index, 1);
    if (dialogLayers.length === 0) unlockBodyScroll();
    notify();
  };
}

export function isTopDialogLayer(token: symbol): boolean {
  return dialogLayers.length > 0 && dialogLayers[dialogLayers.length - 1].token === token;
}

export function getDialogDepth(): number {
  return dialogLayers.length;
}

export function getDialogZIndex(token: symbol): number | null {
  const index = dialogLayers.findIndex((layer) => layer.token === token);
  return index < 0 ? null : Z_INDEX_BASE + index * Z_INDEX_STEP;
}

export function getNextDialogZIndex(): number {
  return Z_INDEX_BASE + dialogLayers.length * Z_INDEX_STEP;
}

export function getTopDialogPanel(): HTMLElement | null {
  return dialogLayers[dialogLayers.length - 1]?.panel ?? null;
}
