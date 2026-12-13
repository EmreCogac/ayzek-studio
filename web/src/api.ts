// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// El yazması API istemcisi (OpenAPI üretimi planlı; bkz. docs/progress). Erişim token'ı bellekte, refresh HttpOnly cookie'de.
import type { Json } from "./types";

let accessToken: string | null = null;
let refreshing: Promise<boolean> | null = null;
const listeners = new Set<() => void>();

export function onAuthChange(fn: () => void) {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}
export function setToken(t: string | null) {
  accessToken = t;
  listeners.forEach((l) => l());
}
export function hasToken() {
  return accessToken !== null;
}

export class ApiError extends Error {
  constructor(public status: number, public code: string, message: string, public details?: unknown) {
    super(message);
  }
}

async function parse(res: Response) {
  const text = await res.text();
  let body: Json = null;
  try {
    body = text ? JSON.parse(text) : null;
  } catch {
    body = text;
  }
  if (!res.ok) {
    const e = (body as { error?: { code?: string; message?: string; details?: unknown } } | null)?.error;
    throw new ApiError(res.status, e?.code ?? "error", e?.message ?? `HTTP ${res.status}`, e?.details);
  }
  return body;
}

export async function refreshSession(): Promise<boolean> {
  if (!refreshing) {
    refreshing = (async () => {
      try {
        const res = await fetch("/api/auth/refresh", { method: "POST", credentials: "same-origin" });
        if (!res.ok) return false;
        const b = (await res.json()) as { access_token: string };
        setToken(b.access_token);
        return true;
      } catch {
        return false;
      } finally {
        setTimeout(() => (refreshing = null), 0);
      }
    })();
  }
  return refreshing;
}

export async function api<T = Json>(path: string, init: { method?: string; body?: unknown; headers?: Record<string, string>; form?: FormData } = {}): Promise<T> {
  const doFetch = () => {
    const headers: Record<string, string> = { ...(init.headers ?? {}) };
    if (accessToken) headers.Authorization = `Bearer ${accessToken}`;
    let body: BodyInit | undefined;
    if (init.form) body = init.form;
    else if (init.body !== undefined) {
      headers["Content-Type"] = "application/json";
      body = JSON.stringify(init.body);
    }
    return fetch(path, { method: init.method ?? "GET", headers, body, credentials: "same-origin" });
  };
  let res = await doFetch();
  if (res.status === 401 && !path.startsWith("/api/auth/") && (await refreshSession())) res = await doFetch();
  return (await parse(res)) as T;
}

export function usd(micro: number | null | undefined): string {
  if (micro === null || micro === undefined) return "—";
  const v = micro / 1_000_000;
  return `$${v < 1 ? v.toFixed(4) : v.toFixed(2)}`;
}
