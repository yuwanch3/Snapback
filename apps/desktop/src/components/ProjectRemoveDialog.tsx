import { useState } from "react";
import type { ProjectInfo } from "../types";
import { useT } from "../i18n";
import { Button, Modal, Spinner, cx } from "./ui";

type RemoveMode = "soft" | "permanent";

export function ProjectRemoveDialog({
  project,
  busy,
  onClose,
  onConfirm,
}: {
  project: ProjectInfo;
  busy: boolean;
  onClose: () => void;
  onConfirm: (permanent: boolean) => void;
}) {
  const t = useT();
  const [mode, setMode] = useState<RemoveMode>("soft");
  const [acknowledged, setAcknowledged] = useState(false);

  const permanent = mode === "permanent";
  const blocked = permanent && !acknowledged;

  return (
    <Modal
      title={t.projectRemoveTitle}
      onClose={onClose}
      dismissible={!busy}
      footer={
        <>
          <Button variant="secondary" size="md" data-autofocus disabled={busy} onClick={onClose}>
            {t.cancel}
          </Button>
          <Button
            variant={permanent ? "danger" : "primary"}
            size="md"
            disabled={busy || blocked}
            onClick={() => onConfirm(permanent)}
          >
            {busy && <Spinner className="h-3 w-3" />}
            {busy
              ? t.projectRemoving
              : permanent
                ? t.projectRemoveConfirmPermanent
                : t.projectRemoveConfirm}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="m-0">{t.projectRemoveBody(project.name)}</p>
        <div className="break-all rounded-md border border-line bg-panel px-3 py-2 font-mono text-xs text-muted [overflow-wrap:anywhere]">
          {t.projectRemovePath(project.root_path)}
        </div>

        <div className="flex flex-col gap-2">
          <label
            className={cx(
              "flex cursor-pointer items-start gap-2.5 rounded-md border px-3 py-2.5",
              !permanent ? "border-accent bg-panel" : "border-line bg-bg hover:bg-panel",
            )}
          >
            <input
              type="radio"
              name="project-remove-mode"
              className="m-0 mt-1 h-[15px] w-[15px] flex-none"
              checked={!permanent}
              disabled={busy}
              onChange={() => setMode("soft")}
            />
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className="text-sm font-semibold">{t.projectRemoveSoft}</span>
              <span className="text-xs leading-5 text-muted">{t.projectRemoveSoftSub}</span>
            </span>
          </label>

          <label
            className={cx(
              "flex cursor-pointer items-start gap-2.5 rounded-md border px-3 py-2.5",
              permanent ? "border-del bg-panel" : "border-line bg-bg hover:bg-panel",
            )}
          >
            <input
              type="radio"
              name="project-remove-mode"
              className="m-0 mt-1 h-[15px] w-[15px] flex-none"
              checked={permanent}
              disabled={busy}
              onChange={() => setMode("permanent")}
            />
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className={cx("text-sm font-semibold", permanent && "text-del")}>
                {t.projectRemovePermanent}
              </span>
              <span className="text-xs leading-5 text-muted">{t.projectRemovePermanentSub}</span>
            </span>
          </label>
        </div>

        {permanent && (
          <div className="flex flex-col gap-2 rounded-md border border-del bg-del-bg px-3 py-2.5">
            <p className="m-0 text-xs leading-5 text-del">{t.projectRemovePermanentWarn}</p>
            <label className="flex items-start gap-2 text-xs font-semibold leading-5 text-fg">
              <input
                type="checkbox"
                className="m-0 mt-0.5 h-[15px] w-[15px] flex-none"
                checked={acknowledged}
                disabled={busy}
                onChange={(event) => setAcknowledged(event.target.checked)}
              />
              <span>{t.projectRemovePermanentCheck}</span>
            </label>
          </div>
        )}
      </div>
    </Modal>
  );
}
