const dialogLayers: symbol[] = [];
let savedBodyOverflow: string | null = null;
let bodyLocked = false;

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

export function pushDialogLayer(token: symbol): () => void {
  dialogLayers.push(token);
  lockBodyScroll();
  let disposed = false;
  return () => {
    if (disposed) return;
    disposed = true;
    const index = dialogLayers.indexOf(token);
    if (index >= 0) dialogLayers.splice(index, 1);
    if (dialogLayers.length === 0) unlockBodyScroll();
  };
}

export function isTopDialogLayer(token: symbol): boolean {
  return dialogLayers.length > 0 && dialogLayers[dialogLayers.length - 1] === token;
}

export function getDialogDepth(): number {
  return dialogLayers.length;
}
