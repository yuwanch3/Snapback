import { useT } from "../i18n";

export function StatusBar({
  version,
  onSupport,
}: {
  version: string;
  onSupport: () => void;
}) {
  const t = useT();
  return (
    <footer className="flex h-[26px] flex-none items-center justify-between gap-4 overflow-hidden whitespace-nowrap border-t border-line bg-panel px-3.5 text-2xs text-muted">
      <span className="truncate">{t.footer}</span>
      <span className="flex flex-none items-center gap-1.5">
        <button
          type="button"
          onClick={onSupport}
          className="cursor-pointer border-0 bg-transparent p-0 text-inherit hover:text-fg hover:underline focus-visible:text-fg focus-visible:underline focus-visible:outline-none"
        >
          {t.supportDeveloper}
        </button>
        <span aria-hidden="true">·</span>
        <span>Snapback {version}</span>
      </span>
    </footer>
  );
}
