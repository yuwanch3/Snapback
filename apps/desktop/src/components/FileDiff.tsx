import { useMemo } from "react";
import type { FileChange, Snapshot, SnapshotDiff } from "../types";
import type { T } from "../i18n";
import { useT } from "../i18n";
import { localizeDiffLine } from "../format";
import type { DiffStatus } from "../hooks/useSnapshotDiff";
import { Button, Spinner, cx } from "./ui";

type RowKind = "add" | "del" | "ctx" | "hunk" | "meta" | "notice";

interface DiffRow {
  kind: RowKind;
  oldNo: number | null;
  newNo: number | null;
  text: string;
}

const HUNK_RE = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

function parseDiff(raw: string, t: T): DiffRow[] {
  const lines = raw.split(/\r?\n/);
  if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
  const rows: DiffRow[] = [];
  let oldNo = 0;
  let newNo = 0;
  for (const line of lines) {
    if (line === "(mode executable berubah)") {
      rows.push({ kind: "notice", oldNo: null, newNo: null, text: t.diffModeChanged });
      continue;
    }
    if (line === "... (diff dipotong karena terlalu besar)") {
      rows.push({ kind: "notice", oldNo: null, newNo: null, text: t.diffTruncated });
      continue;
    }
    if (line.startsWith("... (diff dipotong")) {
      rows.push({ kind: "notice", oldNo: null, newNo: null, text: t.diffTruncated });
      continue;
    }
    const hunk = HUNK_RE.exec(line);
    if (hunk) {
      oldNo = Number.parseInt(hunk[1], 10);
      newNo = Number.parseInt(hunk[2], 10);
      rows.push({ kind: "hunk", oldNo: null, newNo: null, text: line });
      continue;
    }
    if (line.startsWith("--- ") || line.startsWith("+++ ")) {
      rows.push({ kind: "meta", oldNo: null, newNo: null, text: line });
      continue;
    }
    if (line.startsWith("+")) {
      rows.push({ kind: "add", oldNo: null, newNo, text: line.slice(1) });
      newNo += 1;
      continue;
    }
    if (line.startsWith("-")) {
      rows.push({ kind: "del", oldNo, newNo: null, text: line.slice(1) });
      oldNo += 1;
      continue;
    }
    if (line.startsWith(" ")) {
      rows.push({ kind: "ctx", oldNo, newNo, text: line.slice(1) });
      oldNo += 1;
      newNo += 1;
      continue;
    }
    if (line === "") continue;
    rows.push({ kind: "notice", oldNo: null, newNo: null, text: localizeDiffLine(line, t) });
  }
  return rows;
}

const ROW_CLASS: Record<RowKind, string> = {
  add: "bg-add-bg text-add",
  del: "bg-del-bg text-del",
  ctx: "text-fg",
  hunk: "bg-hunk text-muted",
  meta: "text-muted",
  notice: "bg-hunk text-muted",
};

function CenterState({
  children,
  className,
}: {
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cx(
        "flex min-h-0 flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-sm text-muted",
        className,
      )}
    >
      {children}
    </div>
  );
}

export function FileDiff({
  snapshot,
  file,
  status,
  data,
  error,
  onRetry,
}: {
  snapshot: Snapshot;
  file: FileChange | null;
  status: DiffStatus;
  data: SnapshotDiff | null;
  error: string | null;
  onRetry: () => void;
}) {
  const t = useT();
  const entry = useMemo(() => {
    if (!data || !file) return null;
    return data.files.find((item) => item.rel_path === file.rel_path) ?? null;
  }, [data, file]);

  const rows = useMemo(() => {
    if (!entry || entry.is_binary) return [];
    return parseDiff(entry.diff, t);
  }, [entry, t]);

  if (snapshot.changes.length === 0) {
    return <CenterState>{t.noChange}</CenterState>;
  }

  if (!file) {
    return <CenterState>{t.diffPickFile}</CenterState>;
  }

  if (status === "idle" || status === "loading") {
    return (
      <CenterState>
        <span className="inline-flex items-center gap-2">
          <Spinner />
          {t.diffLoading}
        </span>
      </CenterState>
    );
  }

  if (status === "error") {
    return (
      <CenterState>
        <span className="font-semibold text-fg">{t.diffErrorTitle}</span>
        {error && <span className="max-w-full text-xs text-muted [overflow-wrap:anywhere]">{error}</span>}
        <Button variant="secondary" size="xs" onClick={onRetry}>
          {t.retry}
        </Button>
      </CenterState>
    );
  }

  if (!entry) {
    return <CenterState>{t.diffEmpty}</CenterState>;
  }

  if (entry.is_binary) {
    return <CenterState>{t.diffBinary}</CenterState>;
  }

  if (rows.length === 0) {
    return <CenterState>{t.diffEmpty}</CenterState>;
  }

  return (
    <div className="scroll-thin diff-text min-h-0 min-w-0 flex-1 overflow-y-auto overflow-x-hidden py-1 text-fg">
      {rows.map((row, index) => {
        const number =
          row.kind === "add" || row.kind === "ctx"
            ? row.newNo
            : row.kind === "del"
              ? row.oldNo
              : null;
        return (
          <div key={index} className={cx("flex", ROW_CLASS[row.kind])}>
            <span className="w-11 flex-none select-none pr-2.5 text-right tabular-nums text-muted">
              {number ?? ""}
            </span>
            <span className="min-w-0 flex-1 whitespace-pre-wrap break-words pr-3 [overflow-wrap:anywhere]">
              {row.text || " "}
            </span>
          </div>
        );
      })}
    </div>
  );
}
