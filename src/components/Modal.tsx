import { useEffect, useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import { getDialogDepth, isTopDialogLayer, pushDialogLayer } from "../lib/dialogStack";

type ModalSize = "sm" | "md" | "lg" | "xl" | "2xl";

const sizeClasses: Record<ModalSize, string> = {
  sm: "max-w-md",
  md: "max-w-xl",
  lg: "max-w-2xl",
  xl: "max-w-3xl",
  "2xl": "max-w-4xl",
};

const zClasses = {
  modal: 50,
  palette: 60,
  confirm: 70,
} as const;

interface ModalProps {
  title?: string;
  subtitle?: string;
  onClose?: () => void;
  children: ReactNode;
  footer?: ReactNode;
  size?: ModalSize;
  align?: "center" | "top";
  hideHeader?: boolean;
  dismissible?: boolean;
  zLevel?: keyof typeof zClasses;
  bodyClassName?: string;
  ariaLabel?: string;
}

const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "textarea:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "[tabindex]:not([tabindex='-1'])",
].join(",");

function focusableElements(panel: HTMLElement): HTMLElement[] {
  return Array.from(panel.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter((element) => {
    if (element.getAttribute("aria-hidden") === "true") return false;
    return element.getClientRects().length > 0;
  });
}

function canRestoreFocus(element: HTMLElement | null): element is HTMLElement {
  if (!element || !element.isConnected) return false;
  if (element.matches(":disabled")) return false;
  if (element.getAttribute("aria-hidden") === "true" || element.closest("[aria-hidden='true']")) return false;
  if (element.closest("[inert]")) return false;
  return true;
}

export function Modal({
  title,
  subtitle,
  onClose,
  children,
  footer,
  size = "md",
  align = "center",
  hideHeader = false,
  dismissible = true,
  zLevel = "modal",
  bodyClassName = "overflow-auto scroll-thin px-5 py-4",
  ariaLabel,
}: ModalProps) {
  const titleId = useId();
  const tokenRef = useRef<symbol>(Symbol("modal"));
  const onCloseRef = useRef(onClose);
  const dismissibleRef = useRef(dismissible);
  const panelRef = useRef<HTMLDivElement>(null);
  onCloseRef.current = onClose;
  dismissibleRef.current = dismissible;

  useEffect(() => {
    const token = tokenRef.current;
    const removeLayer = pushDialogLayer(token);
    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const panel = panelRef.current;
    if (isTopDialogLayer(token) && panel && !panel.contains(document.activeElement)) {
      const preferred = panel.querySelector<HTMLElement>("[data-autofocus]");
      const focusables = focusableElements(panel);
      (preferred ?? focusables[0] ?? panel).focus({ preventScroll: true });
    }

    const onKey = (event: KeyboardEvent) => {
      if (!isTopDialogLayer(token)) return;
      if (event.key === "Escape") {
        if (!dismissibleRef.current || !onCloseRef.current) return;
        event.preventDefault();
        event.stopPropagation();
        onCloseRef.current();
        return;
      }
      if (event.key !== "Tab" || !panel) return;
      const focusables = focusableElements(panel);
      if (focusables.length === 0) {
        event.preventDefault();
        panel.focus({ preventScroll: true });
        return;
      }
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      const active = document.activeElement;
      if (event.shiftKey) {
        if (active === first || !panel.contains(active)) {
          event.preventDefault();
          last.focus();
        }
      } else if (active === last || !panel.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      removeLayer();
      if (getDialogDepth() === 0) {
        if (canRestoreFocus(previousFocus)) previousFocus.focus({ preventScroll: true });
        else {
          const fallback = document.querySelector<HTMLElement>("[data-app-main]") ?? document.body;
          fallback.focus({ preventScroll: true });
        }
      } else {
        const dialogs = Array.from(document.querySelectorAll<HTMLElement>('[role="dialog"][aria-modal="true"]'));
        const top = dialogs.filter((dialog) => dialog !== panelRef.current).at(-1);
        if (top) {
          const preferred = top.querySelector<HTMLElement>("[data-autofocus]");
          const focusables = focusableElements(top);
          (preferred ?? focusables[0] ?? top).focus({ preventScroll: true });
        }
      }
    };
  }, []);

  const canClose = dismissible && Boolean(onClose);
  const showHeader = !hideHeader && (Boolean(title) || Boolean(subtitle) || canClose);
  const close = () => {
    if (canClose) onClose?.();
  };

  return createPortal(
    <div
      className={`fade-in fixed inset-0 flex overflow-y-auto bg-black/55 p-5 backdrop-blur-[2px] ${align === "top" ? "items-start justify-center pt-[14vh]" : "items-center justify-center"}`}
      style={{ zIndex: zClasses[zLevel] }}
      data-modal-backdrop=""
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && isTopDialogLayer(tokenRef.current)) close();
      }}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={!title ? (ariaLabel ?? "对话框") : undefined}
        aria-labelledby={title ? titleId : undefined}
        tabIndex={-1}
        className={`panel slide-up flex max-h-[88dvh] w-full ${sizeClasses[size]} flex-col overflow-hidden shadow-2xl outline-none`}
      >
        {showHeader ? (
          <div className="flex items-start justify-between gap-4 border-b border-[var(--border)] px-5 py-4">
            <div className="min-w-0">
              {title ? (
                <h2 id={titleId} className="truncate text-ui-lg font-semibold text-[var(--text)]">
                  {title}
                </h2>
              ) : null}
              {subtitle ? <p className="mt-0.5 text-ui-sm leading-relaxed text-[var(--text-faint)]">{subtitle}</p> : null}
            </div>
            {canClose ? (
              <button className="icon-btn shrink-0" onClick={close} aria-label="关闭" data-modal-close="">
                <X size={15} />
              </button>
            ) : null}
          </div>
        ) : null}
        <div className={`min-h-0 flex-1 ${bodyClassName}`}>{children}</div>
        {footer ? (
          <div className="flex shrink-0 items-center justify-end gap-2 border-t border-[var(--border)] px-5 py-3">{footer}</div>
        ) : null}
      </div>
    </div>,
    document.body,
  );
}
