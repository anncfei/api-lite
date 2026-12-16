import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { AlertTriangle, Info, ShieldAlert } from "lucide-react";
import { Modal } from "./Modal";

export type DialogTone = "info" | "warning" | "danger";

export interface ConfirmOptions {
  title: string;
  message: ReactNode;
  detail?: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: DialogTone;
}

export interface NotifyOptions {
  title: string;
  message: ReactNode;
  detail?: ReactNode;
  closeLabel?: string;
  tone?: DialogTone;
}

export interface DialogController {
  confirm(options: ConfirmOptions): Promise<boolean>;
  notify(options: NotifyOptions): Promise<void>;
}

type DialogRequest =
  | { kind: "confirm"; options: ConfirmOptions; resolve: (confirmed: boolean) => void }
  | { kind: "notify"; options: NotifyOptions; resolve: () => void };

const DialogContext = createContext<DialogController | null>(null);

export function useConfirm(): DialogController {
  const controller = useContext(DialogContext);
  if (!controller) throw new Error("useConfirm must be used within ConfirmProvider");
  return controller;
}

export function ConfirmProvider({ children }: { children: ReactNode }) {
  const queueRef = useRef<DialogRequest[]>([]);
  const activeRef = useRef<DialogRequest | null>(null);
  const [active, setActive] = useState<DialogRequest | null>(null);

  const settle = useCallback((result: boolean) => {
    const current = activeRef.current;
    if (!current) return;
    activeRef.current = null;
    queueRef.current.shift();
    if (current.kind === "confirm") current.resolve(result);
    else current.resolve();
    const next = queueRef.current[0] ?? null;
    activeRef.current = next;
    setActive(next);
  }, []);

  const enqueue = useCallback((request: DialogRequest) => {
    queueRef.current.push(request);
    if (!activeRef.current) {
      activeRef.current = request;
      setActive(request);
    }
  }, []);

  const confirm = useCallback(
    (options: ConfirmOptions) =>
      new Promise<boolean>((resolve) => {
        enqueue({ kind: "confirm", options, resolve });
      }),
    [enqueue],
  );

  const notify = useCallback(
    (options: NotifyOptions) =>
      new Promise<void>((resolve) => {
        enqueue({ kind: "notify", options, resolve });
      }),
    [enqueue],
  );

  useEffect(() => {
    return () => {
      const pending = [activeRef.current, ...queueRef.current].filter(Boolean) as DialogRequest[];
      activeRef.current = null;
      queueRef.current = [];
      for (const request of pending) {
        if (request.kind === "confirm") request.resolve(false);
        else request.resolve();
      }
    };
  }, []);

  return (
    <DialogContext.Provider value={{ confirm, notify }}>
      {children}
      {active ? <ConfirmDialogHost request={active} onSettle={settle} /> : null}
    </DialogContext.Provider>
  );
}

function toneIcon(tone: DialogTone) {
  if (tone === "danger") return <ShieldAlert size={18} className="mt-0.5 shrink-0 text-[var(--danger)]" />;
  if (tone === "warning") return <AlertTriangle size={18} className="mt-0.5 shrink-0 text-amber-500" />;
  return <Info size={18} className="mt-0.5 shrink-0 text-[var(--accent)]" />;
}

function ConfirmDialogHost({ request, onSettle }: { request: DialogRequest; onSettle: (result: boolean) => void }) {
  const options = request.options;
  const tone = options.tone ?? "info";

  return (
    <Modal
      title={options.title}
      onClose={() => onSettle(false)}
      size="sm"
      zLevel="confirm"
      footer={
        request.kind === "confirm" ? (
          <>
            <button className="btn btn-outline" data-autofocus onClick={() => onSettle(false)}>
              {request.options.cancelLabel ?? "取消"}
            </button>
            <button
              className={tone === "danger" ? "btn btn-danger" : "btn btn-primary"}
              onClick={() => onSettle(true)}
            >
              {request.options.confirmLabel ?? "确认"}
            </button>
          </>
        ) : (
          <button className="btn btn-primary" data-autofocus onClick={() => onSettle(false)}>
            {request.options.closeLabel ?? "知道了"}
          </button>
        )
      }
    >
      <div className="flex gap-3">
        {toneIcon(tone)}
        <div className="min-w-0 space-y-2">
          <div className="whitespace-pre-wrap text-ui-sm leading-relaxed text-[var(--text-soft)]">{options.message}</div>
          {options.detail ? (
            <div className="break-words rounded-md border border-[var(--border)] bg-[var(--panel-2)] px-2.5 py-2 text-ui-xs leading-relaxed text-[var(--text-faint)]">
              {options.detail}
            </div>
          ) : null}
        </div>
      </div>
    </Modal>
  );
}
