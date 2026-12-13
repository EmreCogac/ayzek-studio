// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "./api";

/** SSE (ADR-0013): bilet → EventSource → job olaylarında sorguları tazele. Kopunca TanStack yoklaması (refetchInterval) devreye girer. */
export function useJobStream() {
  const qc = useQueryClient();
  const [connected, setConnected] = useState(false);
  const last = useRef<string | null>(null);
  useEffect(() => {
    let es: EventSource | null = null;
    let stopped = false;
    let retry: number | undefined;
    const connect = async () => {
      try {
        const { ticket } = await api<{ ticket: string }>("/api/jobs/stream-ticket", { method: "POST" });
        if (stopped) return;
        const q = last.current ? `&last_event_id=${last.current}` : "";
        es = new EventSource(`/api/jobs/stream?ticket=${encodeURIComponent(ticket)}${q}`);
        es.onopen = () => setConnected(true);
        es.addEventListener("job", (e) => {
          last.current = (e as MessageEvent).lastEventId || last.current;
          qc.invalidateQueries({ queryKey: ["jobs"] });
          qc.invalidateQueries({ queryKey: ["costs-overview"] });
        });
        es.onerror = () => {
          setConnected(false);
          es?.close();
          if (!stopped) retry = window.setTimeout(connect, 3000);
        };
      } catch {
        if (!stopped) retry = window.setTimeout(connect, 5000);
      }
    };
    connect();
    return () => {
      stopped = true;
      es?.close();
      window.clearTimeout(retry);
    };
  }, [qc]);
  return connected;
}

export function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(t);
  }, [value, ms]);
  return v;
}

export function fmtDate(s: string) {
  return new Date(s).toLocaleString("tr-TR");
}
export function fmtDuration(ms: number | null | undefined) {
  if (!ms) return "—";
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
