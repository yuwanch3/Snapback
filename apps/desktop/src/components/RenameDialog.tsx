import { useState, type FormEvent } from "react";
import type { Snapshot } from "../types";
import { useT } from "../i18n";
import { Button, Modal, Spinner } from "./ui";

export function RenameDialog({
  snapshot,
  saving,
  onSave,
  onCancel,
}: {
  snapshot: Snapshot;
  saving: boolean;
  onSave: (label: string | null) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const [draft, setDraft] = useState(snapshot.label ?? "");
  const trimmed = draft.trim();
  const current = (snapshot.label ?? "").trim();
  const dirty = trimmed !== current;

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!dirty || saving) return;
    onSave(trimmed.length > 0 ? trimmed : null);
  };

  return (
    <Modal
      title={t.renameTitle}
      onClose={onCancel}
      dismissible={!saving}
      footer={
        <>
          <Button variant="secondary" size="md" disabled={saving} onClick={onCancel}>
            {t.cancel}
          </Button>
          <Button
            variant="primary"
            size="md"
            type="submit"
            form="rename-form"
            disabled={!dirty || saving}
          >
            {saving && <Spinner className="h-3 w-3" />}
            {saving ? t.renameSaving : t.renameSave}
          </Button>
        </>
      }
    >
      <form id="rename-form" onSubmit={submit}>
        <label className="flex flex-col gap-1.5">
          <span className="font-semibold">{t.renameLabel}</span>
          <input
            data-autofocus
            type="text"
            value={draft}
            maxLength={200}
            disabled={saving}
            placeholder={t.renamePlaceholder}
            onChange={(event) => setDraft(event.target.value)}
            className="h-9 w-full rounded-md border border-line bg-bg px-3 text-fg placeholder:text-muted focus-visible:outline-offset-[-2px] disabled:opacity-50"
          />
        </label>
        <p className="m-0 mt-2 text-xs text-muted">{t.renameHint}</p>
      </form>
    </Modal>
  );
}
