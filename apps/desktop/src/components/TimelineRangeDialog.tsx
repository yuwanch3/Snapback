import { useState, type FormEvent } from "react";
import { useT } from "../i18n";
import { formatRangeSpan } from "../format";
import { Button, Modal } from "./ui";

export interface TimelineRange {
  id: string;
  name: string;
  startMs: number;
  endMs: number;
}

function floorMinute(ms: number): number {
  return Math.floor(ms / 60_000) * 60_000;
}

function toDateTimeLocal(ms: number): string {
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function makeRangeId(): string {
  const random = Math.random().toString(36).slice(2, 8);
  return `range-${Date.now().toString(36)}-${random}`;
}

const inputClass =
  "h-9 w-full rounded-md border border-line bg-bg px-2.5 text-sm text-fg placeholder:text-muted focus-visible:outline-offset-[-2px]";

export function TimelineRangeDialog({
  ranges,
  nowMs,
  onAdd,
  onDelete,
  onClose,
}: {
  ranges: TimelineRange[];
  nowMs: number;
  onAdd: (range: TimelineRange) => void;
  onDelete: (id: string) => void;
  onClose: () => void;
}) {
  const t = useT();
  const [name, setName] = useState("");
  const [startValue, setStartValue] = useState(() =>
    toDateTimeLocal(floorMinute(nowMs) - 3_600_000),
  );
  const [endValue, setEndValue] = useState(() => toDateTimeLocal(floorMinute(nowMs)));
  const [error, setError] = useState<string | null>(null);

  const sortedRanges = [...ranges].sort((a, b) => a.startMs - b.startMs);

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const parsedStart = Date.parse(startValue);
    const parsedEnd = Date.parse(endValue);
    if (!Number.isFinite(parsedStart) || !Number.isFinite(parsedEnd)) {
      setError(t.timelineRangeInvalidTime);
      return;
    }
    const startMs = floorMinute(parsedStart);
    const endMs = floorMinute(parsedEnd) + 59_999;
    if (endMs < startMs) {
      setError(t.timelineRangeInvalidOrder);
      return;
    }
    const overlaps = ranges.some(
      (range) => startMs <= range.endMs && range.startMs <= endMs,
    );
    if (overlaps) {
      setError(t.timelineRangeOverlap);
      return;
    }
    onAdd({
      id: makeRangeId(),
      name: name.trim(),
      startMs,
      endMs,
    });
    setName("");
    setError(null);
  };

  return (
    <Modal
      title={t.timelineRangeTitle}
      onClose={onClose}
      footer={
        <Button variant="secondary" size="md" onClick={onClose}>
          {t.close}
        </Button>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="m-0 text-xs leading-5 text-muted">{t.timelineRangeSub}</p>

        <form className="flex flex-col gap-3" onSubmit={submit}>
          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-semibold">{t.timelineRangeName}</span>
            <input
              data-autofocus
              type="text"
              value={name}
              maxLength={100}
              placeholder={t.timelineRangeNamePlaceholder}
              onChange={(event) => {
                setName(event.target.value);
                setError(null);
              }}
              className={inputClass}
            />
          </label>
          <div className="grid grid-cols-2 gap-3">
            <label className="flex min-w-0 flex-col gap-1.5">
              <span className="text-xs font-semibold">{t.timelineRangeStart}</span>
              <input
                type="datetime-local"
                step={60}
                value={startValue}
                onChange={(event) => {
                  setStartValue(event.target.value);
                  setError(null);
                }}
                className={inputClass}
              />
            </label>
            <label className="flex min-w-0 flex-col gap-1.5">
              <span className="text-xs font-semibold">{t.timelineRangeEnd}</span>
              <input
                type="datetime-local"
                step={60}
                value={endValue}
                onChange={(event) => {
                  setEndValue(event.target.value);
                  setError(null);
                }}
                className={inputClass}
              />
            </label>
          </div>
          {error && (
            <p role="alert" className="m-0 text-xs font-semibold text-del">
              {error}
            </p>
          )}
          <div className="flex justify-end">
            <Button variant="primary" size="sm" type="submit">
              {t.timelineRangeAdd}
            </Button>
          </div>
        </form>

        <div className="border-t border-line pt-3">
          {sortedRanges.length === 0 ? (
            <p className="m-0 text-xs text-muted">{t.timelineRangeEmpty}</p>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-2 p-0">
              {sortedRanges.map((range) => {
                const label = range.name.trim() || t.timelineRangeDefaultName;
                const deleteLabel = t.timelineRangeDeleteLabel(label);
                return (
                  <li
                    key={range.id}
                    className="flex items-start justify-between gap-3 rounded-md border border-line bg-panel px-3 py-2"
                  >
                    <span className="flex min-w-0 flex-col gap-0.5">
                      <span className="truncate text-sm font-semibold">{label}</span>
                      <span className="truncate text-2xs tabular-nums text-muted">
                        {formatRangeSpan(range.startMs, range.endMs, t)}
                      </span>
                    </span>
                    <Button
                      variant="ghost"
                      size="xs"
                      aria-label={deleteLabel}
                      title={deleteLabel}
                      onClick={() => {
                        onDelete(range.id);
                        setError(null);
                      }}
                      className="flex-none text-muted hover:text-del"
                    >
                      {t.timelineRangeDelete}
                    </Button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </div>
    </Modal>
  );
}
