import { useState } from "react";
import type { ProjectInfo } from "../types";
import { useT } from "../i18n";
import { Button, Modal, Spinner } from "./ui";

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

  const pickMode = (next: RemoveMode) => {
    setMode(next);
    setAcknowledged(false);
  };

  return (
    <Modal
      title={t.projectRemoveTitle(project.name)}
      onClose={onClose}
      dismissible={!busy}
      maxWidth={460}
      headerClassName="px-5 py-3 pr-3"
      bodyClassName="px-5 pb-4 pt-0"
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
      <div className="flex flex-col gap-4">
        <div className="flex min-w-0 flex-col gap-0.5">
          <span>{t.projectRemoveBody}</span>
          <span
            className="truncate font-mono text-xs text-muted"
            title={project.root_path}
          >
            {project.root_path}
          </span>
        </div>

        <div role="radiogroup" className="flex flex-col gap-3">
          <label className="flex cursor-pointer items-start gap-2.5">
            <input
              type="radio"
              name="project-remove-mode"
              className="m-0 mt-0.5 h-[15px] w-[15px] flex-none"
              style={{ accentColor: "var(--accent)" }}
              checked={!permanent}
              disabled={busy}
              onChange={() => pickMode("soft")}
            />
            <span className="flex min-w-0 flex-col">
              <span className="font-semibold">{t.projectRemoveSoft}</span>
              <span className="text-muted">{t.projectRemoveSoftSub}</span>
            </span>
          </label>

          <label className="flex cursor-pointer items-start gap-2.5">
            <input
              type="radio"
              name="project-remove-mode"
              className="m-0 mt-0.5 h-[15px] w-[15px] flex-none"
              style={{ accentColor: "var(--del)" }}
              checked={permanent}
              disabled={busy}
              onChange={() => pickMode("permanent")}
            />
            <span className="flex min-w-0 flex-col">
              <span className="font-semibold">{t.projectRemovePermanent}</span>
              <span className="text-muted">{t.projectRemovePermanentSub}</span>
            </span>
          </label>
        </div>

        {permanent && (
          <label className="flex cursor-pointer items-center gap-2.5 border-t border-line pt-3">
            <input
              type="checkbox"
              className="m-0 h-[14px] w-[14px] flex-none"
              style={{ accentColor: "var(--del)" }}
              checked={acknowledged}
              disabled={busy}
              onChange={(event) => setAcknowledged(event.target.checked)}
            />
            <span>{t.projectRemovePermanentCheck}</span>
          </label>
        )}
      </div>
    </Modal>
  );
}
