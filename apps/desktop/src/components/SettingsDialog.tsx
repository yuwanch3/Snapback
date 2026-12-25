import { useState } from "react";
import type { GcResult, ProjectInfo } from "../types";
import { useT, type Lang } from "../i18n";
import type { ThemePref } from "../hooks/useTheme";
import { errorText, formatBytes } from "../format";
import { Button, Modal, Spinner, cx } from "./ui";

function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (next: T) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="inline-flex overflow-hidden rounded-md border border-line"
    >
      {options.map((option, index) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={active}
            data-autofocus={index === 0 ? true : undefined}
            onClick={() => onChange(option.value)}
            className={cx(
              "focus-inset h-[30px] border-l border-line px-3.5 text-sm first:border-l-0",
              active ? "bg-sel font-semibold text-fg" : "bg-transparent text-muted hover:text-fg",
            )}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

export function SettingsDialog({
  dataDir,
  autostart,
  theme,
  onThemeChange,
  lang,
  onLangChange,
  onClose,
  onAutostartChange,
  activeProject,
  onWatchHiddenChange,
  onOpenDataDir,
  onGc,
}: {
  dataDir: string;
  autostart: boolean;
  theme: ThemePref;
  onThemeChange: (theme: ThemePref) => void;
  lang: Lang;
  onLangChange: (lang: Lang) => void;
  onClose: () => void;
  onAutostartChange: (enabled: boolean) => Promise<void>;
  activeProject: ProjectInfo | null;
  onWatchHiddenChange: (enabled: boolean) => Promise<void>;
  onOpenDataDir: () => void;
  onGc: () => Promise<GcResult>;
}) {
  const t = useT();
  const [autoBusy, setAutoBusy] = useState(false);
  const [hiddenBusy, setHiddenBusy] = useState(false);
  const [gcBusy, setGcBusy] = useState(false);
  const [gcDone, setGcDone] = useState<string | null>(null);
  const [gcError, setGcError] = useState<string | null>(null);

  const toggleAutostart = async (next: boolean) => {
    setAutoBusy(true);
    try {
      await onAutostartChange(next);
    } finally {
      setAutoBusy(false);
    }
  };

  const toggleHidden = async (next: boolean) => {
    setHiddenBusy(true);
    try {
      await onWatchHiddenChange(next);
    } finally {
      setHiddenBusy(false);
    }
  };

  const runGc = async () => {
    setGcBusy(true);
    setGcDone(null);
    setGcError(null);
    try {
      const gc = await onGc();
      setGcDone(
        t.gcDone(gc.snapshots_deleted, gc.blobs_deleted, formatBytes(gc.bytes_reclaimed)),
      );
    } catch (err) {
      setGcError(errorText(err));
    } finally {
      setGcBusy(false);
    }
  };

  return (
    <Modal title={t.settingsTitle} onClose={onClose} bodyClassName="px-5 py-1">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line py-3.5">
        <b className="font-semibold">{t.theme}</b>
        <Segmented
          label={t.theme}
          value={theme}
          onChange={onThemeChange}
          options={[
            { value: "light", label: t.light },
            { value: "dark", label: t.darkT },
            { value: "system", label: t.system },
          ]}
        />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line py-3.5">
        <b className="font-semibold">{t.language}</b>
        <Segmented
          label={t.language}
          value={lang}
          onChange={onLangChange}
          options={[
            { value: "id", label: "Indonesia" },
            { value: "en", label: "English" },
          ]}
        />
      </div>

      <label className="flex cursor-pointer items-center justify-between gap-4 border-b border-line py-3.5">
        <span className="min-w-0">
          <b className="font-semibold">{t.autostart}</b>
          <br />
          <span className="text-muted">{t.autostartSub}</span>
        </span>
        <input
          type="checkbox"
          className="m-0 h-[18px] w-[18px] flex-none"
          checked={autostart}
          disabled={autoBusy}
          onChange={(event) => void toggleAutostart(event.target.checked)}
        />
      </label>

      {activeProject && (
        <label className="flex cursor-pointer items-center justify-between gap-4 border-b border-line py-3.5">
          <span className="min-w-0">
            <b className="font-semibold">{t.hiddenWatch}</b>
            <br />
            <span className="text-muted">{t.hiddenWatchSub}</span>
          </span>
          <input
            type="checkbox"
            className="m-0 h-[18px] w-[18px] flex-none"
            checked={Boolean(activeProject.watch_hidden)}
            disabled={hiddenBusy}
            onChange={(event) => void toggleHidden(event.target.checked)}
          />
        </label>
      )}

      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line py-3.5">
        <span className="min-w-0 flex-[1_1_220px]">
          <b className="font-semibold">{t.dataDir}</b>
          <br />
          <span className="break-all text-muted [overflow-wrap:anywhere]">{dataDir || "-"}</span>
        </span>
        <Button variant="secondary" size="xs" onClick={onOpenDataDir}>
          {t.open}
        </Button>
      </div>

      <div className="py-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <span className="min-w-0 flex-[1_1_260px]">
            <b className="font-semibold">{t.cleanup}</b>
            <br />
            <span className="text-muted">{t.cleanupSub}</span>
          </span>
          <Button variant="secondary" size="xs" disabled={gcBusy} onClick={() => void runGc()}>
            {gcBusy && <Spinner className="h-3 w-3" />}
            {gcBusy ? t.cleaning : t.cleanNow}
          </Button>
        </div>
        {gcDone && (
          <p className="m-0 mt-2 text-xs text-add" role="status">
            {gcDone}
          </p>
        )}
        {gcError && (
          <p className="m-0 mt-2 text-xs" role="alert">
            <span className="font-semibold text-del">{t.gcFailedTitle}</span>{" "}
            <span className="break-all text-muted [overflow-wrap:anywhere]">{gcError}</span>
          </p>
        )}
      </div>
    </Modal>
  );
}
