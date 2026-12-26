import {
  forwardRef,
  useEffect,
  useId,
  useRef,
  type ButtonHTMLAttributes,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { useT } from "../i18n";
import type { ToastItem } from "../hooks/useToasts";
import { fallbackTrigger } from "../focus-return";
import { IconX } from "./icons";

export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

export function Spinner({ className }: { className?: string }) {
  return (
    <span
      role="status"
      aria-hidden="true"
      className={cx(
        "inline-block h-3.5 w-3.5 flex-none animate-spin rounded-full border-2 border-current border-t-transparent",
        className,
      )}
    />
  );
}

type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
type ButtonSize = "md" | "sm" | "xs";

const BUTTON_VARIANT: Record<ButtonVariant, string> = {
  primary: "border border-accent bg-accent font-semibold text-on-accent hover:opacity-90",
  secondary: "border border-line bg-bg text-fg hover:bg-panel",
  ghost: "border border-transparent bg-transparent text-fg hover:bg-sel",
  danger: "border border-del bg-bg font-semibold text-del hover:bg-del-bg",
};

const BUTTON_SIZE: Record<ButtonSize, string> = {
  md: "h-[34px] px-4 text-sm",
  sm: "h-[32px] px-3 text-sm",
  xs: "h-[30px] px-3 text-sm",
};

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** No horizontal padding (used for icon-only header buttons). */
  square?: boolean;
};

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  {
    variant = "secondary",
    size = "sm",
    square = false,
    type = "button",
    className,
    ...rest
  },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      className={cx(
        "inline-flex flex-none select-none items-center justify-center gap-1.5 whitespace-nowrap rounded-md font-normal transition-colors disabled:cursor-not-allowed disabled:opacity-50",
        square ? "h-7 w-7 p-0" : BUTTON_SIZE[size],
        BUTTON_VARIANT[variant],
        className,
      )}
      {...rest}
    />
  );
});

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function visibleFocusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => el.getClientRects().length > 0 && !el.hasAttribute("hidden"),
  );
}

export function Modal({
  title,
  subtitle,
  maxWidth,
  onClose,
  dismissible = true,
  headerClassName,
  scrollable = true,
  children,
  footer,
  bodyClassName,
}: {
  title: string;
  subtitle?: string;
  maxWidth?: number;
  onClose: () => void;
  /** When false, Escape and overlay clicks are ignored (e.g. while busy). */
  dismissible?: boolean;
  headerClassName?: string;
  scrollable?: boolean;
  children: ReactNode;
  footer?: ReactNode;
  bodyClassName?: string;
}) {
  const t = useT();
  const dialogRef = useRef<HTMLDivElement>(null);
  const titleId = useId();

  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const dismissRef = useRef(dismissible);
  dismissRef.current = dismissible;

  useEffect(() => {
    const active =
      document.activeElement instanceof HTMLElement && document.activeElement !== document.body
        ? document.activeElement
        : null;
    const previous = active ?? fallbackTrigger();
    const node = dialogRef.current;
    if (!node) return;
    const auto = node.querySelector<HTMLElement>("[data-autofocus]");
    if (auto) {
      auto.focus();
    } else {
      const first = visibleFocusables(node)[0];
      if (first) first.focus();
      else {
        node.focus();
      }
    }
    return () => {
      if (!previous || !previous.isConnected) return;
      const isFocusable = () =>
        previous.isConnected &&
        !(previous as HTMLButtonElement).disabled &&
        !previous.hasAttribute("disabled");
      const giveBack = () => {
        if (!isFocusable()) return false;
        previous.focus();
        return document.activeElement === previous;
      };
      if (giveBack()) return;
      // The trigger can still be disabled while a close handler finishes
      // clearing its busy state; retry briefly unless focus moved elsewhere.
      let frames = 0;
      const retry = () => {
        const active = document.activeElement;
        const lost = !active || active === document.body;
        if (!lost || frames++ > 30) return;
        if (giveBack()) return;
        window.requestAnimationFrame(retry);
      };
      window.requestAnimationFrame(retry);
    };
  }, []);

  // Listen on the document so Escape and the focus trap keep working even when
  // focus falls back to <body> (for example after the focused control becomes
  // disabled while a dialog action is busy).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (event.key === "Escape") {
        event.preventDefault();
        if (dismissRef.current) closeRef.current();
        return;
      }
      if (event.key !== "Tab") return;
      const node = dialogRef.current;
      if (!node) return;
      const items = visibleFocusables(node);
      if (items.length === 0) {
        event.preventDefault();
        node.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (event.shiftKey) {
        if (active === first || !node.contains(active)) {
          event.preventDefault();
          last.focus();
        }
      } else if (active === last || !node.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  const onOverlayDown = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    // Keep the browser from moving focus to <body> before we restore it.
    event.preventDefault();
    if (dismissRef.current) closeRef.current();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-6"
      onMouseDown={onOverlayDown}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        style={maxWidth !== undefined ? { maxWidth: `${maxWidth}px` } : undefined}
        className="flex max-h-full w-full max-w-[560px] flex-col overflow-hidden rounded-lg border border-line bg-bg text-fg outline-none"
      >
        <div
          className={cx(
            "flex flex-none items-center justify-between gap-3",
            headerClassName ?? "border-b border-line px-5 py-3.5",
          )}
        >
          <div className="flex min-w-0 flex-1 items-baseline gap-2.5">
            <h2 id={titleId} className="m-0 flex-none text-[16px] font-semibold leading-[22px]">
              {title}
            </h2>
            {subtitle && <span className="truncate text-sm text-muted">{subtitle}</span>}
          </div>
          <Button
            variant="ghost"
            size="xs"
            square
            aria-label={t.close}
            title={t.close}
            disabled={!dismissible}
            onClick={onClose}
            className="text-muted hover:text-fg"
          >
            <IconX className="h-4 w-4" />
          </Button>
        </div>
        <div
          className={cx(
            "scroll-thin min-h-0 flex-1",
            scrollable ? "overflow-y-auto" : "overflow-hidden",
            bodyClassName ?? "px-5 py-4",
          )}
        >
          {children}
        </div>
        {footer && (
          <div className="flex flex-none flex-wrap items-center justify-end gap-2 border-t border-line px-5 py-3">
            {footer}
          </div>
        )}
      </div>
    </div>
  );
}

const TOAST_BORDER: Record<ToastItem["tone"], string> = {
  info: "border-l-accent",
  success: "border-l-add",
  error: "border-l-del",
};

export function ToastHost({
  toasts,
  onDismiss,
}: {
  toasts: ToastItem[];
  onDismiss: (id: number) => void;
}) {
  const t = useT();
  if (toasts.length === 0) return null;
  return (
    <div
      className="pointer-events-none fixed bottom-9 right-4 z-[60] flex w-[360px] max-w-[calc(100vw-32px)] flex-col items-end gap-2"
      aria-live="polite"
    >
      {toasts.map((toast) => (
        <div
          key={toast.id}
          role={toast.tone === "error" ? "alert" : "status"}
          className={cx(
            "pointer-events-auto flex w-full items-start gap-2 rounded-md border border-l-2 border-line bg-panel px-3 py-2 text-fg",
            TOAST_BORDER[toast.tone],
          )}
        >
          <div className="min-w-0 flex-1">
            <div className="text-sm font-semibold leading-[18px] [overflow-wrap:anywhere]">{toast.text}</div>
            {toast.detail && (
              <div className="mt-0.5 text-xs leading-[16px] text-muted [overflow-wrap:anywhere]">
                {toast.detail}
              </div>
            )}
          </div>
          <button
            type="button"
            aria-label={t.dismissToast}
            title={t.close}
            onClick={() => onDismiss(toast.id)}
            className="-mr-1 -mt-0.5 flex h-6 w-6 flex-none items-center justify-center rounded-md text-muted hover:bg-sel hover:text-fg"
          >
            <IconX className="h-3.5 w-3.5" />
          </button>
        </div>
      ))}
    </div>
  );
}
