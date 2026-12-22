import { useEffect, useMemo, useState } from "react";
import type { McpPlanEntry } from "../types";
import { api } from "../api";
import { errorText } from "../format";
import {
  Badge,
  Button,
  IconCheck,
  IconChevronDown,
  IconPlug,
  IconShield,
  Modal,
  Spinner,
  cx,
} from "./ui";

function statusLabel(entry: McpPlanEntry): string {
  if (entry.installed) return "Baru dipasang";
  switch (entry.status) {
    case "akan_ditambahkan":
      return entry.file_exists ? "Akan ditambahkan" : "Siap dipasang";
    case "akan_diperbarui":
      return "Akan diperbarui";
    case "sudah_terpasang":
      return "Sudah terpasang";
    case "tersedia":
      return entry.file_exists ? "Belum terpasang" : "Config belum ada";
    default:
      return entry.status;
  }
}

function statusTone(entry: McpPlanEntry): "mint" | "amber" | "neutral" {
  if (entry.installed || entry.status === "sudah_terpasang") return "mint";
  if (entry.status === "akan_diperbarui") return "amber";
  return "neutral";
}

function snippetText(snippet: unknown): string {
  if (typeof snippet === "string") return snippet;
  try {
    return JSON.stringify(snippet, null, 2);
  } catch {
    return String(snippet);
  }
}

export function McpHelperModal({ onClose }: { onClose: () => void }) {
  const [entries, setEntries] = useState<McpPlanEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .mcpPlan()
      .then((list) => {
        if (alive) setEntries(list);
      })
      .catch((err) => {
        if (alive) {
          setError(errorText(err));
          setEntries([]);
        }
      });
    return () => {
      alive = false;
    };
  }, []);

  const ordered = useMemo(() => {
    if (!entries) return [];
    return [...entries].sort(
      (a, b) =>
        Number(Boolean(b.installed)) - Number(Boolean(a.installed)) ||
        Number(b.file_exists) - Number(a.file_exists),
    );
  }, [entries]);

  const install = async (client: string) => {
    setInstalling(client);
    setError(null);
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
      const item = updated[0];
      if (item) {
        if (item.installed) {
          setNote(
            `${item.label} berhasil diatur${item.backup_path ? ` · backup: ${item.backup_path}` : ""}. Jalankan ulang ${item.label} agar MCP server Snapback terbaca.`,
          );
        } else {
          setNote(`${item.label} sudah berisi entri Snapback; tidak ada file yang diubah.`);
        }
      }
    } catch (err) {
      setError(errorText(err));
    } finally {
      setInstalling(null);
    }
  };

  return (
    <Modal
      title="Asisten Koneksi MCP"
      subtitle="Hubungkan AI client ke Snapback lewat satu klik — aman, dengan backup otomatis."
      icon={<IconPlug className="h-5 w-5" />}
      onClose={onClose}
      wide
      footer={
        <Button variant="secondary" onClick={onClose}>
          Tutup
        </Button>
      }
    >
      <div className="mb-3 flex items-start gap-2 rounded-xl border border-ink-700/80 bg-ink-900/60 px-3 py-2.5 text-xs leading-relaxed text-ink-300">
        <IconShield className="mt-0.5 h-4 w-4 flex-none text-mint-400" />
        <p>
          Sebelum mengubah config yang sudah ada, Snapback membuat backup{" "}
          <code className="font-mono text-ink-200">&lt;nama-file&gt;.snapback-backup-YYYYMMDD-HHMMSS</code>{" "}
          di folder yang sama dan menggabungkan entri baru tanpa menghapus konfigurasi lain milikmu.
        </p>
      </div>

      {note && (
        <div className="mb-3 flex items-start gap-2 rounded-xl border border-mint-500/35 bg-mint-500/10 px-3 py-2.5 text-xs leading-relaxed text-mint-400">
          <IconCheck className="mt-0.5 h-4 w-4 flex-none" />
          <span className="break-words">{note}</span>
        </div>
      )}
      {error && (
        <div className="mb-3 rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2.5 text-xs leading-relaxed text-rose-200">
          {error}
        </div>
      )}

      {entries === null ? (
        <div className="flex items-center justify-center gap-2 py-8 text-sm text-ink-400">
          <Spinner /> Mendeteksi config AI client…
        </div>
      ) : ordered.length === 0 ? (
        <p className="rounded-xl border border-dashed border-ink-700 px-3 py-6 text-center text-sm text-ink-400">
          Tidak ada AI client yang terdeteksi di mesin ini.
        </p>
      ) : (
        <ul className="space-y-2">
          {ordered.map((entry) => {
            const open = expanded === entry.client;
            const busy = installing === entry.client;
            const done = Boolean(entry.installed) || entry.status === "sudah_terpasang";
            const label = entry.status === "akan_diperbarui" ? "Perbarui" : "Pasang";
            return (
              <li
                key={entry.client}
                className={cx(
                  "rounded-xl border bg-ink-900/60 px-3 py-3",
                  entry.installed ? "border-mint-500/40" : "border-ink-700/80",
                )}
              >
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold text-ink-100">{entry.label}</span>
                  <span className="font-mono text-[11px] text-ink-400">{entry.client}</span>
                  <Badge tone={statusTone(entry)}>{statusLabel(entry)}</Badge>
                  {entry.file_exists && (
                    <Badge tone="muted">config terdeteksi</Badge>
                  )}
                  <span className="ml-auto">
                    <Button
                      variant={done ? "secondary" : entry.status === "akan_diperbarui" ? "warn" : "primary"}
                      className="!px-2.5 !py-1 !text-xs"
                      disabled={done || busy || installing !== null}
                      onClick={() => void install(entry.client)}
                      title={done ? "Entri Snapback sudah ada di config ini" : `Tulis entri Snapback ke ${entry.config_path}`}
                    >
                      {busy ? (
                        <Spinner className="h-3.5 w-3.5" />
                      ) : done ? (
                        <IconCheck className="h-3.5 w-3.5" />
                      ) : (
                        <IconPlug className="h-3.5 w-3.5" />
                      )}
                      {busy ? "Memasang…" : done ? "Sudah terpasang" : label}
                    </Button>
                  </span>
                </div>

                <div className="mt-1.5 break-all font-mono text-[11.5px] leading-snug text-ink-400">
                  {entry.config_path}
                </div>
                {entry.backup_path && (
                  <div className="mt-1 break-all text-[11px] text-amber-400">
                    Backup: <span className="font-mono">{entry.backup_path}</span>
                  </div>
                )}

                <button
                  type="button"
                  className="mt-2 inline-flex items-center gap-1 rounded-md px-1 py-0.5 text-[11px] text-ink-300 transition hover:text-ink-100"
                  aria-expanded={open}
                  onClick={() => setExpanded(open ? null : entry.client)}
                >
                  <IconChevronDown
                    className={cx("h-3.5 w-3.5 transition-transform", open && "rotate-180")}
                  />
                  {open ? "Sembunyikan entri" : "Lihat entri yang ditulis"}
                </button>
                {open && (
                  <pre className="scrollbar-thin mt-1.5 max-h-48 overflow-auto rounded-lg border border-ink-700 bg-ink-950/80 p-2.5 font-mono text-[11px] leading-relaxed text-ink-200">
                    {snippetText(entry.snippet)}
                  </pre>
                )}
              </li>
            );
          })}
        </ul>
      )}

      <p className="mt-3 text-[11px] leading-relaxed text-ink-400">
        Entri yang ditulis menjalankan <code className="font-mono text-ink-300">snapback mcp</code>{" "}
        lewat stdio. Setelah memasang, restart AI client lalu minta agent memanggil tool{" "}
        <code className="font-mono text-ink-300">snapback_checkpoint</code> atau{" "}
        <code className="font-mono text-ink-300">snapback_begin_run</code>.
      </p>
    </Modal>
  );
}
