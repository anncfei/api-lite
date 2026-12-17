import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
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
  | { id: number; kind: "confirm"; options: ConfirmOptions; resolve: (confirmed: boolean) => void }
  | { id: number; kind: "notify"; options: NotifyOptions; resolve: () => void };

export const CONFIRM_ARM_MS = 300;

const DialogContext = createContext<DialogController | null>(null);

export function useConfirm(): DialogController {
  const controller = useContext(DialogContext);
  if (!controller) throw new Error("useConfirm must be used within ConfirmProvider");
  return controller;
}

export function ConfirmProvider({ children }: { children: ReactNode }) {
  const queueRef = useRef<DialogRequest[]>([]);
  const activeRef = useRef<DialogRequest | null>(null);
  const nextIdRef = useRef(0);
  const lastSettleAtRef = useRef<number | null>(null);
  const [active, setActive] = useState<DialogRequest | null>(null);

  const settle = useCallback((id: number, result: boolean) => {
    const current = activeRef.current;
    if (!current || current.id !== id) return;
    lastSettleAtRef.current = Date.now();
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
        enqueue({ id: ++nextIdRef.current, kind: "confirm", options, resolve });
      }),
    [enqueue],
  );

  const notify = useCallback(
    (options: NotifyOptions) =>
      new Promise<void>((resolve) => {
        enqueue({ id: ++nextIdRef.current, kind: "notify", options, resolve });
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

  const controller = useMemo(() => ({ confirm, notify }), [confirm, notify]);
  const armedAfter = lastSettleAtRef.current === null ? 0 : lastSettleAtRef.current + CONFIRM_ARM_MS;

  return (
    <DialogContext.Provider value={controller}>
      {children}
      {active ? (
        <ConfirmDialogHost key={active.id} request={active} armedAfter={armedAfter} onSettle={settle} />
      ) : null}
    </DialogContext.Provider>
  );
}

function toneIcon(tone: DialogTone) {
  if (tone === "danger") return <ShieldAlert size={18} className="mt-0.5 shrink-0 text-[var(--danger)]" />;
  if (tone === "warning") return <AlertTriangle size={18} className="mt-0.5 shrink-0 text-amber-500" />;
  return <Info size={18} className="mt-0.5 shrink-0 text-[var(--accent)]" />;
}

function ConfirmDialogHost({
  request,
  armedAfter,
  onSettle,
}: {
  request: DialogRequest;
  armedAfter: number;
  onSettle: (id: number, result: boolean) => void;
}) {
  const options = request.options;
  const tone = options.tone ?? "info";
  const settlingRef = useRef(false);
  const [armed, setArmed] = useState(() => Date.now() >= armedAfter);

  useEffect(() => {
    if (Date.now() >= armedAfter) {
      setArmed(true);
      return;
    }
    setArmed(false);
    const timer = window.setTimeout(() => setArmed(true), Math.max(0, armedAfter - Date.now()));
    return () => window.clearTimeout(timer);
  }, [armedAfter]);

  const settleOnce = (result: boolean, event?: MouseEvent<HTMLButtonElement>, requireArmed = false) => {
    if (event?.detail && event.detail > 1) return;
    if (requireArmed && (!armed || Date.now() < armedAfter)) return;
    if (settlingRef.current) return;
    settlingRef.current = true;
    onSettle(request.id, result);
  };
  const settleDismiss = () => {
    if (settlingRef.current) return;
    settlingRef.current = true;
    onSettle(request.id, false);
  };

  return (
    <Modal
      title={options.title}
      onClose={settleDismiss}
      size="sm"
      zLevel="confirm"
      footer={
        request.kind === "confirm" ? (
          <>
            <button
              className="btn btn-outline"
              data-autofocus
              data-confirm-cancel=""
              onClick={(event) => settleOnce(false, event)}
            >
              {request.options.cancelLabel ?? "取消"}
            </button>
            <button
              className={tone === "danger" ? "btn btn-danger" : "btn btn-primary"}
              data-confirm-action=""
              disabled={!armed}
              onClick={(event) => settleOnce(true, event, true)}
            >
              {request.options.confirmLabel ?? "确认"}
            </button>
          </>
        ) : (
          <button
            className="btn btn-primary"
            data-autofocus
            data-confirm-action=""
            disabled={!armed}
            onClick={(event) => settleOnce(false, event, true)}
          >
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
