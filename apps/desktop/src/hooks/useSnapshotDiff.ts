import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { errorText } from "../format";
import type { SnapshotDiff } from "../types";

export type DiffStatus = "idle" | "loading" | "ready" | "error";

interface DiffState {
  key: string;
  status: DiffStatus;
  data: SnapshotDiff | null;
  error: string | null;
}

/**
 * Lazily loads the diff for one snapshot the first time its files tab is
 * shown. The result stays cached while the snapshot remains selected.
 */
export function useSnapshotDiff(rootPath: string, snapshotId: number, enabled: boolean) {
  const key = `${rootPath}::${snapshotId}`;
  const [state, setState] = useState<DiffState>(() => ({
    key,
    status: "idle",
    data: null,
    error: null,
  }));
  const stateRef = useRef(state);
  stateRef.current = state;
  const reqId = useRef(0);

  const load = useCallback(() => {
    const myReq = ++reqId.current;
    const myKey = `${rootPath}::${snapshotId}`;
    setState({ key: myKey, status: "loading", data: null, error: null });
    api
      .snapshotDiff(rootPath, snapshotId)
      .then((data) => {
        if (reqId.current === myReq) setState({ key: myKey, status: "ready", data, error: null });
      })
      .catch((err) => {
        if (reqId.current === myReq) {
          setState({ key: myKey, status: "error", data: null, error: errorText(err) });
        }
      });
  }, [rootPath, snapshotId]);

  useEffect(() => {
    if (!enabled) return;
    const current = stateRef.current;
    if (current.key === key && current.status !== "idle") return;
    load();
  }, [enabled, key, load]);

  const retry = useCallback(() => {
    if (enabled) load();
  }, [enabled, load]);

  const active: DiffState =
    state.key === key ? state : { key, status: "idle", data: null, error: null };

  return {
    status: active.status,
    data: active.data,
    error: active.error,
    retry,
  };
}
