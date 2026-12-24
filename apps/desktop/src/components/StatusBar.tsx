import { useT } from "../i18n";

export function StatusBar({ version }: { version: string }) {
  const t = useT();
  return (
    <footer className="flex h-[26px] flex-none items-center justify-between gap-4 overflow-hidden whitespace-nowrap border-t border-line bg-panel px-3.5 text-2xs text-muted">
      <span className="truncate">{t.footer}</span>
      <span className="flex-none">Snapback {version}</span>
    </footer>
  );
}
