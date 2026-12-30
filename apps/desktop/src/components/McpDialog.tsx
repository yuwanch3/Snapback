import { useCallback, useEffect, useMemo, useState } from "react";
import type { McpPlanEntry } from "../types";
import { api } from "../api";
import { useT } from "../i18n";
import { errorText } from "../format";
import { Button, Modal, Spinner } from "./ui";
import { IconCheck, IconChevronDown } from "./icons";

function snippetText(snippet: unknown): string {
  if (typeof snippet === "string") return snippet;
  try {
    return JSON.stringify(snippet, null, 2);
  } catch {
    return String(snippet);
  }
}

function isDone(entry: McpPlanEntry): boolean {
  return Boolean(entry.installed) || entry.status === "sudah_terpasang";
}

interface Note {
  tone: "add" | "muted";
  text: string;
}

export function McpDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const [entries, setEntries] = useState<McpPlanEntry[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [installing, setInstalling] = useState<string | null>(null);
  const [installError, setInstallError] = useState<string | null>(null);
  const [note, setNote] = useState<Note | null>(null);
  const [expanded, setExpanded] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setEntries(null);
    setLoadError(null);
    api
      .mcpPlan()
      .then((list) => {
        if (alive) setEntries(list);
      })
      .catch((err) => {
        if (alive) {
          setLoadError(errorText(err));
          setEntries([]);
        }
      });
    return () => {
      alive = false;
    };
  }, [reloadKey]);

  const ordered = useMemo(() => {
    if (!entries) return [];
    return [...entries].sort(
      (a, b) =>
        Number(isDone(b)) - Number(isDone(a)) ||
        Number(b.file_exists) - Number(a.file_exists),
    );
  }, [entries]);

  const install = useCallback(
    async (client: string) => {
      setInstalling(client);
      setInstallError(null);
      setNote(null);
      try {
        const updated = await api.mcpInstall(client);
        setEntries((prev) => {
          const next = [...(prev ?? [])];
          for (const item of updated) {
            const index = next.findIndex((entry) => entry.client === item.client);
            if (index >= 0) next[index] = item;
            else next.push(item);
          }
          return next;
        });
        const item = updated.find((entry) => entry.installed) ?? updated[0];
        if (item) {
          setNote(
            item.installed
              ? { tone: "add", text: t.mcpInstalledNote(item.label, item.backup_path ?? null) }
              : { tone: "muted", text: t.mcpAlreadyNote(item.label) },
          );
        }
      } catch (err) {
        setInstallError(errorText(err));
      } finally {
        setInstalling(null);
      }
    },
    [t],
  );

  return (
    <Modal title={t.mcpTitle} onClose={onClose} bodyClassName="px-5 pb-4 pt-3">
      <div className="flex flex-col gap-3">
        <p className="m-0 text-muted">{t.mcpSub}</p>
        <p className="m-0 text-xs leading-relaxed text-muted">{t.mcpInfo}</p>

        {note && (
          <p
            className={
              note.tone === "add"
                ? "m-0 break-words text-xs text-add [overflow-wrap:anywhere]"
                : "m-0 break-words text-xs text-muted [overflow-wrap:anywhere]"
            }
            role="status"
          >
            {note.text}
          </p>
        )}

        {installError && (
          <p className="m-0 text-xs" role="alert">
            <span className="font-semibold text-del">{t.mcpInstallFailed}</span>{" "}
            <span className="break-all text-muted [overflow-wrap:anywhere]">{installError}</span>
          </p>
        )}

        {entries === null ? (
          <div className="flex items-center justify-center gap-2 py-8 text-muted">
            <Spinner />
            {t.mcpDetecting}
          </div>
        ) : loadError ? (
          <div className="flex flex-col items-start gap-2 py-4" role="alert">
            <p className="m-0 text-xs">
              <span className="font-semibold text-del">{t.mcpPlanFailedTitle}</span>{" "}
              <span className="break-all text-muted [overflow-wrap:anywhere]">{loadError}</span>
            </p>
            <Button variant="secondary" size="xs" onClick={() => setReloadKey((key) => key + 1)}>
              {t.retry}
            </Button>
          </div>
        ) : ordered.length === 0 ? (
          <p className="m-0 py-4 text-muted">{t.mcpEmpty}</p>
        ) : (
          <div className="flex flex-col">
            {ordered.map((entry) => {
              const done = isDone(entry);
              const open = expanded === entry.client;
              const busy = installing === entry.client;
              return (
                <div key={entry.client} className="border-b border-line py-2.5 last:border-b-0">
                  <div className="flex items-center gap-3">
                    <div className="min-w-0 flex-1">
                      <b className="font-semibold">{entry.label}</b>
                      <div className="break-all text-2xs text-muted [overflow-wrap:anywhere]">
                        {entry.config_path}
                      </div>
                      {entry.backup_path && (
                        <div className="break-all text-2xs text-muted [overflow-wrap:anywhere]">
                          {t.mcpBackup(entry.backup_path)}
                        </div>
                      )}
                      <button
                        type="button"
                        aria-expanded={open}
                        onClick={() => setExpanded(open ? null : entry.client)}
                        className="mt-0.5 inline-flex items-center gap-1 text-2xs font-semibold text-accent-text hover:underline"
                      >
                        <IconChevronDown
                          className={open ? "h-3 w-3 rotate-180" : "h-3 w-3"}
                        />
                        {open ? t.mcpHideEntry : t.mcpShowEntry}
                      </button>
                    </div>
                    {done ? (
                      <span className="flex flex-none items-center gap-1 whitespace-nowrap text-xs font-semibold text-add">
                        <IconCheck className="h-3.5 w-3.5" />
                        {t.mcpInstalled}
                      </span>
                    ) : (
                      <Button
                        variant="secondary"
                        size="xs"
                        disabled={installing !== null}
                        onClick={() => void install(entry.client)}
                      >
                        {busy && <Spinner className="h-3 w-3" />}
                        {busy
                          ? t.mcpInstalling
                          : entry.status === "akan_diperbarui"
                            ? t.mcpUpdate
                            : t.mcpInstall}
                      </Button>
                    )}
                  </div>
                  {open && (
                    <pre className="scroll-thin m-0 mt-2 max-h-44 overflow-auto whitespace-pre-wrap break-words rounded-md border border-line bg-panel p-2.5 font-mono text-xs leading-[18px] [overflow-wrap:anywhere]">
                      {snippetText(entry.snippet)}
                    </pre>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </Modal>
  );
}
