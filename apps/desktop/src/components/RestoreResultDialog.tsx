import { useEffect, useMemo, useRef, useState } from "react";
import type { RestoreResult } from "../types";
import { useT } from "../i18n";
import { copyText } from "../clipboard";
import { buildAiMessage, formatClock } from "../format";
import { Button, Modal, cx } from "./ui";
import { IconCheck, IconCopy } from "./icons";

function FileList({
  heading,
  hint,
  files,
}: {
  heading: string;
  hint?: string;
  files: string[];
}) {
  if (files.length === 0) return null;
  return (
    <div>
      <div className="text-xs font-semibold">
        {heading}
        {hint && <span className="font-normal text-muted"> ({hint})</span>}
      </div>
      <ul className="m-0 mt-1 list-none p-0 font-mono text-xs leading-[18px]">
        {files.map((file) => (
          <li key={file} className="break-all [overflow-wrap:anywhere]">
            {file}
          </li>
        ))}
      </ul>
    </div>
  );
}

function CountBox({
  value,
  label,
  tone,
}: {
  value: number;
  label: string;
  tone: "add" | "del" | "muted";
}) {
  return (
    <div className="rounded-md border border-line bg-panel px-3 py-2">
      <div
        className={cx(
          "text-xl font-semibold leading-6 tabular-nums",
          tone === "add" ? "text-add" : tone === "del" ? "text-del" : "text-muted",
        )}
      >
        {value}
      </div>
      <div className="text-2xs leading-4 text-muted">{label}</div>
    </div>
  );
}

export function RestoreResultDialog({
  result,
  onClose,
}: {
  result: RestoreResult;
  onClose: () => void;
}) {
  const t = useT();
  const openedAt = useMemo(() => formatClock(Date.now()), []);
  const message = useMemo(() => buildAiMessage(result, openedAt, t), [result, openedAt, t]);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );

  const copy = async () => {
    const ok = await copyText(message);
    setCopyState(ok ? "copied" : "failed");
    if (timer.current !== null) window.clearTimeout(timer.current);
    if (ok) {
      timer.current = window.setTimeout(() => setCopyState("idle"), 2500);
    }
  };

  const restored = result.restored_files;
  const deleted = result.deleted_files;
  const skipped = result.skipped_files;
  const total = restored.length + deleted.length + skipped.length;

  return (
    <Modal
      title={t.doneTitle}
      onClose={onClose}
      footer={
        <>
          {copyState === "failed" && (
            <span className="mr-auto text-xs text-del" role="alert">
              {t.copyFailed}
            </span>
          )}
          <Button variant="secondary" size="md" data-autofocus onClick={onClose}>
            {t.close}
          </Button>
          <Button variant="primary" size="md" onClick={() => void copy()}>
            {copyState === "copied" ? <IconCheck className="h-4 w-4" /> : <IconCopy className="h-4 w-4" />}
            {copyState === "copied" ? t.copied : t.copyAi}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="m-0">{t.doneBody}</p>

        <div className="grid grid-cols-3 gap-2">
          <CountBox value={restored.length} label={t.restoredCount} tone="add" />
          <CountBox value={deleted.length} label={t.deletedCount} tone="del" />
          <CountBox value={skipped.length} label={t.skippedCount} tone="muted" />
        </div>

        {total === 0 && <p className="m-0 text-muted">{t.noneTouched}</p>}

        <FileList heading={t.restoredFiles} files={restored} />
        <FileList heading={t.deletedFiles} hint={t.deletedFilesHint} files={deleted} />
        <FileList heading={t.skippedFiles} hint={t.skippedFilesHint} files={skipped} />

        {(result.safety_backup_id != null || result.post_restore_snapshot_id != null) && (
          <div className="flex flex-wrap gap-x-4 gap-y-1 text-2xs text-muted">
            {result.safety_backup_id != null && <span>{t.safetyBackup(result.safety_backup_id)}</span>}
            {result.post_restore_snapshot_id != null && (
              <span>{t.postSnapshot(result.post_restore_snapshot_id)}</span>
            )}
          </div>
        )}

        <div>
          <div className="mb-1.5 text-xs font-semibold">{t.aiMessage}</div>
          <pre className="scroll-thin m-0 max-h-44 overflow-y-auto whitespace-pre-wrap break-words rounded-md border border-line bg-panel p-3 font-mono text-xs leading-[18px] [overflow-wrap:anywhere]">
            {message}
          </pre>
        </div>
      </div>
    </Modal>
  );
}
