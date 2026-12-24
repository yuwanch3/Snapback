import { useCallback, useEffect, useRef, useState } from "react";

export type ToastTone = "info" | "success" | "error";

export interface ToastItem {
  id: number;
  tone: ToastTone;
  text: string;
  detail?: string;
}

export function useToasts() {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const seq = useRef(0);
  const timers = useRef<number[]>([]);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id));
  }, []);

  const pushToast = useCallback(
    (tone: ToastTone, text: string, detail?: string) => {
      const id = ++seq.current;
      setToasts((prev) => [...prev.slice(-2), { id, tone, text, detail }]);
      const timer = window.setTimeout(
        () => dismissToast(id),
        tone === "error" ? 7000 : 4500,
      );
      timers.current.push(timer);
    },
    [dismissToast],
  );

  const clearToasts = useCallback(() => setToasts([]), []);

  useEffect(
    () => () => {
      for (const timer of timers.current) window.clearTimeout(timer);
      timers.current = [];
    },
    [],
  );

  return { toasts, pushToast, dismissToast, clearToasts };
}
