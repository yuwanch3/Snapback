import type { ReactNode } from "react";
import { useT } from "../i18n";
import { Button, Modal, Spinner } from "./ui";

/** Generic destructive-confirmation modal used by trash purge and permanent actions. */
export function ConfirmDialog({
  title,
  children,
  confirmLabel,
  busyLabel,
  busy = false,
  confirmDisabled = false,
  onConfirm,
  onCancel,
}: {
  title: string;
  children: ReactNode;
  confirmLabel: string;
  busyLabel?: string;
  busy?: boolean;
  confirmDisabled?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const t = useT();
  return (
    <Modal
      title={title}
      onClose={onCancel}
      dismissible={!busy}
      footer={
        <>
          <Button variant="secondary" size="md" data-autofocus disabled={busy} onClick={onCancel}>
            {t.cancel}
          </Button>
          <Button
            variant="danger"
            size="md"
            disabled={busy || confirmDisabled}
            onClick={onConfirm}
          >
            {busy && <Spinner className="h-3 w-3" />}
            {busy ? (busyLabel ?? confirmLabel) : confirmLabel}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">{children}</div>
    </Modal>
  );
}
