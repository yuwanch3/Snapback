import type { FileChange, FileChangeKind } from "../types";
import { formatBytes, KIND_LABEL, KIND_MARKER } from "../format";
import { Badge, cx } from "./ui";

export interface ChangeCounts {
  added: number;
  modified: number;
  deleted: number;
  total: number;
}

export function countChanges(changes: FileChange[]): ChangeCounts {
  const counts: ChangeCounts = { added: 0, modified: 0, deleted: 0, total: changes.length };
  for (const change of changes) {
    if (change.kind === "added") counts.added += 1;
    else if (change.kind === "modified") counts.modified += 1;
    else counts.deleted += 1;
  }
  return counts;
}

export const KIND_TEXT: Record<FileChangeKind, string> = {
  added: "text-mint-400",
  modified: "text-amber-400",
  deleted: "text-rose-300",
};

export const KIND_BADGE: Record<FileChangeKind, "mint" | "amber" | "danger"> = {
  added: "mint",
  modified: "amber",
  deleted: "danger",
};

/** Compact "+ Baru 2  ~ Diubah 3  − Dihapus 1" badges. */
export function ChangeBadges({ changes }: { changes: FileChange[] }) {
  const counts = countChanges(changes);
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {counts.added > 0 && (
        <Badge tone="mint">
          <span className="font-mono font-bold">+</span> Baru {counts.added}
        </Badge>
      )}
      {counts.modified > 0 && (
        <Badge tone="amber">
          <span className="font-mono font-bold">~</span> Diubah {counts.modified}
        </Badge>
      )}
      {counts.deleted > 0 && (
        <Badge tone="danger">
          <span className="font-mono font-bold">−</span> Dihapus {counts.deleted}
        </Badge>
      )}
      {counts.total === 0 && <Badge tone="muted">Tanpa perubahan file</Badge>}
    </div>
  );
}

function sizeLabel(change: FileChange): string {
  if (change.kind === "added") {
    return change.new_size != null ? `+${formatBytes(change.new_size)}` : "";
  }
  if (change.kind === "deleted") {
    return change.old_size != null ? formatBytes(change.old_size) : "";
  }
  const before = change.old_size != null ? formatBytes(change.old_size) : "?";
  const after = change.new_size != null ? formatBytes(change.new_size) : "?";
  return `${before} → ${after}`;
}

export function FileChangeRow({
  change,
  checked,
  onToggle,
  disabled,
}: {
  change: FileChange;
  checked?: boolean;
  onToggle?: (next: boolean) => void;
  disabled?: boolean;
}) {
  const interactive = typeof onToggle === "function";
  const content = (
    <>
      {interactive && (
        <input
          type="checkbox"
          className="h-4 w-4 flex-none accent-mint-500"
          checked={Boolean(checked)}
          disabled={disabled}
          onChange={(event) => onToggle?.(event.target.checked)}
        />
      )}
      <span
        className={cx("w-3 flex-none text-center font-mono text-sm font-bold", KIND_TEXT[change.kind])}
        title={KIND_LABEL[change.kind]}
      >
        {KIND_MARKER[change.kind]}
      </span>
      <span
        className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-ink-100"
        title={change.rel_path}
      >
        {change.rel_path}
      </span>
      <span className="flex-none whitespace-nowrap text-[11px] tabular-nums text-ink-400">
        {sizeLabel(change)}
      </span>
    </>
  );

  if (interactive) {
    return (
      <label
        className={cx(
          "flex items-center gap-2.5 rounded-lg px-2 py-1.5 text-sm transition hover:bg-ink-800/70",
          disabled ? "cursor-not-allowed opacity-60" : "cursor-pointer",
        )}
        title={`${KIND_LABEL[change.kind]}: ${change.rel_path}`}
      >
        {content}
      </label>
    );
  }
  return (
    <div className="flex items-center gap-2.5 rounded-lg px-2 py-1.5 text-sm">
      {content}
    </div>
  );
}
