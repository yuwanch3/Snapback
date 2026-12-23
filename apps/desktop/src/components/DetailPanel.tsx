import { useEffect, useMemo, useState } from "react";
import type { RunInfo, Snapshot, SnapshotDiff } from "../types";
import { api } from "../api";
import { errorText, formatClock, KIND_LABEL, KIND_MARKER, relativeTime } from "../format";
import { KIND_BADGE, KIND_TEXT, FileChangeRow } from "./Changes";
import { Badge, Button, IconChevronDown, IconSpark, IconStar, IconUndo, Spinner, cx } from "./ui";

interface DetailPanelProps {
  snapshot: Snapshot;
  rootPath: string;
  runs: RunInfo[];
  busy: boolean;
  nowMs: number;
  onSaveLabel: (label: string | null) => void;
  onRestoreFiles: (relPaths: string[]) => void;
  onUndoRun: (run: RunInfo, files?: string[]) => void;
}

function LabelEditor({
  snapshot,
  busy,
  onSaveLabel,
}: {
  snapshot: Snapshot;
  busy: boolean;
  onSaveLabel: (label: string | null) => void;
}) {
  const current = snapshot.label?.trim() ?? "";
  const [draft, setDraft] = useState(snapshot.label ?? "");

  useEffect(() => {
    setDraft(snapshot.label ?? "");
  }, [snapshot.id, snapshot.label]);

  const trimmed = draft.trim();
  const dirty = trimmed !== current;

  return (
    <section
      className="mb-4 rounded-xl border border-ink-800 bg-ink-900/50 px-3 py-2.5"
      aria-label="Label dan simpanan permanen"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-[13px] font-semibold uppercase tracking-wide text-ink-300">
          Label titik ini
        </h3>
        <span className="inline-flex items-center gap-1.5 text-[11px] text-ink-400">
          <IconStar
            filled={snapshot.pinned}
            className={cx("h-3.5 w-3.5", snapshot.pinned ? "text-amber-300" : "text-ink-500")}
          />
          {snapshot.pinned
            ? "Disimpan permanen"
            : current
              ? "Dilindungi lewat label"
              : "Belum disimpan permanen"}
        </span>
      </div>
      <form
        className="mt-2 flex flex-wrap items-center gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (!dirty || busy) return;
          onSaveLabel(trimmed.length > 0 ? trimmed : null);
        }}
      >
        <input
          type="text"
          value={draft}
          maxLength={200}
          disabled={busy}
          onChange={(event) => setDraft(event.target.value)}
          placeholder="mis. Arsip sebelum redesign"
          className="min-w-[10rem] flex-1 rounded-lg border border-ink-700 bg-ink-850 px-2.5 py-1.5 text-xs text-ink-100 outline-none transition placeholder:text-ink-600 focus:border-mint-500/60 disabled:opacity-50"
          aria-label="Label snapshot"
        />
        <Button
          type="submit"
          variant="secondary"
          className="!px-2.5 !py-1 !text-xs"
          disabled={busy || !dirty}
        >
          Simpan label
        </Button>
        {current.length > 0 && (
          <Button
            variant="ghost"
            className="!px-2.5 !py-1 !text-xs"
            disabled={busy}
            onClick={() => onSaveLabel(null)}
          >
            Hapus label
          </Button>
        )}
      </form>
      <p className="mt-1.5 text-[11px] leading-snug text-ink-400">
        Snapshot berlabel atau disimpan permanen tidak akan dihapus pembersihan otomatis.
      </p>
    </section>
  );
}

function RunCard({
  run,
  busy,
  nowMs,
  onUndoRun,
}: {
  run: RunInfo;
  busy: boolean;
  nowMs: number;
  onUndoRun: (run: RunInfo, files?: string[]) => void;
}) {
  const [showFiles, setShowFiles] = useState(false);
  const [picked, setPicked] = useState<Set<string>>(new Set());

  // A new run lifecycle (re-started snapshot or ended) resets the selection.
  useEffect(() => {
    setPicked(new Set());
  }, [run.id, run.ended_at, run.active]);

  const files = run.touched_files;
  const allPicked = files.length > 0 && picked.size === files.length;
  const timeRange = `${formatClock(run.started_at)}–${run.ended_at ? formatClock(run.ended_at) : "sekarang"}`;

  const toggle = (rel: string, next: boolean) => {
    setPicked((prev) => {
      const updated = new Set(prev);
      if (next) updated.add(rel);
      else updated.delete(rel);
      return updated;
    });
  };

  return (
    <div
      className={cx(
        "rounded-xl border bg-ink-900/70",
        run.active ? "border-mint-500/40" : "border-ink-700/80",
      )}
    >
      <div className="p-3">
        <div className="flex flex-wrap items-center gap-2">
          <span className="min-w-0 break-all font-mono text-[13px] font-semibold text-ink-100">
            {run.actor}
          </span>
          {run.parent_run_id && <Badge tone="neutral">subagent</Badge>}
          {run.active && (
            <Badge tone="mint">
              <span className="pulse-dot inline-block h-1.5 w-1.5 rounded-full bg-mint-400" />
              Aktif
            </Badge>
          )}
          <span className="ml-auto whitespace-nowrap text-[11px] text-ink-400">
            {timeRange} · {relativeTime(run.started_at, nowMs)}
          </span>
        </div>

        {run.task_summary && (
          <p className="mt-1 text-[13px] leading-snug text-ink-300">{run.task_summary}</p>
        )}
        <div className="mt-1 text-[11px] text-ink-400">
          {files.length === 0
            ? "Tidak ada perubahan file yang tercatat untuk sesi ini."
            : `${files.length} file disentuh sesi ini`}
        </div>

        {files.length > 0 && (
          <div className="mt-2.5 flex flex-wrap items-center gap-2">
            <Button
              variant="danger"
              className="!px-2.5 !py-1 !text-xs"
              disabled={busy}
              onClick={() => onUndoRun(run)}
              title="Kembalikan file yang disentuh sesi ini ke kondisi sebelum sesi dimulai"
            >
              <IconUndo className="h-3.5 w-3.5" />
              Batalkan bagian ini saja
            </Button>
            <button
              type="button"
              className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs text-ink-300 transition hover:bg-ink-800 hover:text-ink-100"
              aria-expanded={showFiles}
              onClick={() => setShowFiles((open) => !open)}
            >
              <IconChevronDown
                className={cx("h-3.5 w-3.5 transition-transform", showFiles && "rotate-180")}
              />
              {showFiles ? "Sembunyikan file" : "Pilih file tertentu"}
            </button>
          </div>
        )}
      </div>

      {showFiles && files.length > 0 && (
        <div className="border-t border-ink-800 px-2 py-2">
          <div className="flex items-center justify-between gap-2 px-2 pb-1 text-[11px] text-ink-400">
            <span>Centang file yang ingin dibatalkan saja.</span>
            <button
              type="button"
              className="flex-none text-mint-400 hover:underline"
              onClick={() => setPicked(allPicked ? new Set() : new Set(files.map((f) => f.rel_path)))}
            >
              {allPicked ? "Kosongkan" : "Pilih semua"}
            </button>
          </div>
          {files.map((change) => (
            <FileChangeRow
              key={change.rel_path}
              change={change}
              checked={picked.has(change.rel_path)}
              onToggle={(next) => toggle(change.rel_path, next)}
              disabled={busy}
            />
          ))}
          <div className="mt-2 flex flex-wrap items-center justify-end gap-2 px-1">
            <span className="mr-auto text-[11px] text-ink-400">
              {picked.size > 0 ? `${picked.size} file dipilih` : "Belum ada file dipilih"}
            </span>
            <Button
              variant="warn"
              className="!px-2.5 !py-1 !text-xs"
              disabled={busy || picked.size === 0}
              onClick={() =>
                onUndoRun(
                  run,
                  files.filter((f) => picked.has(f.rel_path)).map((f) => f.rel_path),
                )
              }
            >
              <IconUndo className="h-3.5 w-3.5" />
              Batalkan {picked.size} file terpilih
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

function diffLineClass(line: string): string {
  if (line.startsWith("+++") || line.startsWith("---")) return "text-ink-300";
  if (line.startsWith("@@")) return "text-sky-300";
  if (line.startsWith("+")) return "text-mint-400";
  if (line.startsWith("-")) return "text-rose-300";
  return "text-ink-300";
}

function DiffLines({ text }: { text: string }) {
  return (
    <pre className="scrollbar-thin max-h-64 overflow-auto bg-ink-950/70 px-3 py-2 font-mono text-[11.5px] leading-relaxed">
      {text.split("\n").map((line, index) => (
        <div key={index} className={diffLineClass(line)}>
          {line.length > 0 ? line : " "}
        </div>
      ))}
    </pre>
  );
}

function DiffSection({ rootPath, snapshotId }: { rootPath: string; snapshotId: number }) {
  const [open, setOpen] = useState(false);
  const [diff, setDiff] = useState<SnapshotDiff | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setOpen(false);
    setDiff(null);
    setError(null);
    setLoading(false);
  }, [rootPath, snapshotId]);

  const toggle = async () => {
    if (open) {
      setOpen(false);
      return;
    }
    setOpen(true);
    if (diff || loading) return;
    setLoading(true);
    setError(null);
    try {
      setDiff(await api.snapshotDiff(rootPath, snapshotId));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="mt-4 border-t border-ink-800 pt-3">
      <button
        type="button"
        className="inline-flex items-center gap-1.5 rounded-md px-1 py-0.5 text-xs font-medium text-ink-300 transition hover:text-ink-100"
        aria-expanded={open}
        onClick={() => void toggle()}
      >
        <IconSpark className="h-3.5 w-3.5" />
        {open ? "Tutup diff" : "Lihat perubahan (diff) di titik ini"}
      </button>

      {open && (
        <div className="mt-2 space-y-2">
          {loading && (
            <div className="flex items-center gap-2 px-1 py-2 text-xs text-ink-400">
              <Spinner className="h-3.5 w-3.5" /> Memuat diff…
            </div>
          )}
          {error && (
            <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
              Gagal memuat diff: {error}
            </div>
          )}
          {diff && diff.files.length === 0 && (
            <p className="px-1 text-xs text-ink-400">
              Tidak ada perubahan isi file yang bisa dibandingkan dengan titik sebelumnya.
            </p>
          )}
          {diff?.files.map((file) => (
            <div key={file.rel_path} className="overflow-hidden rounded-lg border border-ink-700/80">
              <div className="flex items-center gap-2 border-b border-ink-800 bg-ink-900 px-2.5 py-1.5">
                <span className={cx("flex-none font-mono text-xs font-bold", KIND_TEXT[file.change])}>
                  {KIND_MARKER[file.change]}
                </span>
                <span
                  className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink-200"
                  title={file.rel_path}
                >
                  {file.rel_path}
                </span>
                <Badge tone={KIND_BADGE[file.change]}>{KIND_LABEL[file.change]}</Badge>
              </div>
              {file.is_binary ? (
                <div className="bg-ink-950/70 px-3 py-2 font-mono text-[11.5px] italic text-ink-400">
                  Binary file changed
                </div>
              ) : (
                <DiffLines text={file.diff} />
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export function DetailPanel({
  snapshot,
  rootPath,
  runs,
  busy,
  nowMs,
  onSaveLabel,
  onRestoreFiles,
  onUndoRun,
}: DetailPanelProps) {
  const [picked, setPicked] = useState<Set<string>>(new Set());

  useEffect(() => {
    setPicked(new Set());
  }, [snapshot.id, snapshot.project_id]);

  const changes = snapshot.changes;
  const searched = useMemo(() => new Set(changes.map((c) => c.rel_path)), [changes]);
  const pickedCount = Array.from(picked).filter((rel) => searched.has(rel)).length;
  const allPicked = changes.length > 0 && pickedCount === changes.length;

  const orderedRuns = useMemo(
    () =>
      [...runs].sort(
        (a, b) => Number(b.active) - Number(a.active) || b.started_at - a.started_at,
      ),
    [runs],
  );

  const toggle = (rel: string, next: boolean) => {
    setPicked((prev) => {
      const updated = new Set(prev);
      if (next) updated.add(rel);
      else updated.delete(rel);
      return updated;
    });
  };

  const restorePicked = () => {
    const relPaths = changes.filter((c) => picked.has(c.rel_path)).map((c) => c.rel_path);
    if (relPaths.length > 0) onRestoreFiles(relPaths);
  };

  return (
    <div>
      <LabelEditor snapshot={snapshot} busy={busy} onSaveLabel={onSaveLabel} />

      <section aria-label="Sesi dan subagent">
        <div className="mb-2 flex items-baseline justify-between gap-2">
          <h3 className="text-[13px] font-semibold uppercase tracking-wide text-ink-300">
            Sesi &amp; subagent
          </h3>
          <span className="text-[11px] text-ink-400">{runs.length} sesi tercatat</span>
        </div>
        {orderedRuns.length === 0 ? (
          <p className="rounded-xl border border-dashed border-ink-700 px-3 py-3 text-xs leading-relaxed text-ink-400">
            Belum ada sesi agent yang tercatat. Jalankan agent lewat{" "}
            <code className="font-mono text-ink-300">snapback run -- &lt;perintah&gt;</code> atau
            hubungkan lewat MCP (<code className="font-mono text-ink-300">snapback_begin_run</code>)
            agar perubahan tiap subagent bisa dibatalkan terpisah.
          </p>
        ) : (
          <div className="space-y-2">
            {orderedRuns.map((run) => (
              <RunCard key={run.id} run={run} busy={busy} nowMs={nowMs} onUndoRun={onUndoRun} />
            ))}
          </div>
        )}
      </section>

      <section className="mt-4 border-t border-ink-800 pt-3" aria-label="Perubahan file di titik ini">
        <div className="mb-1.5 flex items-center justify-between gap-2">
          <h3 className="text-[13px] font-semibold uppercase tracking-wide text-ink-300">
            Perubahan file di titik ini
          </h3>
          {changes.length > 0 && (
            <button
              type="button"
              className="flex-none text-xs text-mint-400 hover:underline"
              onClick={() =>
                setPicked(allPicked ? new Set() : new Set(changes.map((c) => c.rel_path)))
              }
            >
              {allPicked ? "Kosongkan pilihan" : "Pilih semua"}
            </button>
          )}
        </div>

        {changes.length === 0 ? (
          <p className="rounded-xl border border-dashed border-ink-700 px-3 py-3 text-xs text-ink-400">
            Tidak ada perubahan file pada titik ini dibanding titik sebelumnya.
          </p>
        ) : (
          <>
            <div className="rounded-xl border border-ink-800 bg-ink-900/50 px-1 py-1.5">
              {changes.map((change) => (
                <FileChangeRow
                  key={change.rel_path}
                  change={change}
                  checked={picked.has(change.rel_path)}
                  onToggle={(next) => toggle(change.rel_path, next)}
                  disabled={busy}
                />
              ))}
            </div>
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
              <p className="min-w-[12rem] flex-1 text-[11px] leading-snug text-ink-400">
                Hanya file yang dicentang yang dikembalikan ke kondisi titik ini; file lain
                dibiarkan. Titik aman otomatis dibuat lebih dulu.
              </p>
              <Button
                variant="secondary"
                className="!px-2.5 !py-1 !text-xs"
                disabled={busy || pickedCount === 0}
                onClick={restorePicked}
              >
                Pulihkan {pickedCount > 0 ? `${pickedCount} ` : ""}file terpilih
              </Button>
            </div>
          </>
        )}

        <DiffSection rootPath={rootPath} snapshotId={snapshot.id} />
      </section>
    </div>
  );
}
