// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Maliyet: USD harcama, raporlar, bütçeler, onay bekleyenler (ADR-0007). Kredi/cüzdan yoktur.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError, usd } from "../api";
import { useAuth } from "../App";
import { JobResult } from "../components/JobView";
import type { Job } from "../types";

interface Overview { today_usd_micro: number; month_usd_micro: number; pending_estimate_usd_micro: number; awaiting_approval: number; providers: { id: string; balance_usd_micro: number | null; low: boolean }[]; approval_threshold_usd_micro: number | null }
interface Row { key: string; actual_usd_micro: number; estimate_usd_micro: number; jobs: number }
interface Budget { id: string; scope: string; scope_key: string; period: string; limit_usd_micro: number; mode: string; active: boolean }

const GROUPS = [["day", "Gün"], ["provider", "Sağlayıcı"], ["model", "Model"], ["user", "Kullanıcı"], ["capability", "Yetenek"]];

export function Costs() {
  const { user } = useAuth();
  const isAdmin = user?.role === "owner" || user?.role === "admin";
  const qc = useQueryClient();
  const [group, setGroup] = useState("day");
  const ov = useQuery({ queryKey: ["costs-overview"], queryFn: () => api<Overview>("/api/costs/overview") });
  const rep = useQuery({ queryKey: ["costs-report", group], queryFn: () => api<{ rows: Row[]; total_actual_usd_micro: number }>(`/api/costs/summary?group_by=${group}`) });
  const pending = useQuery({ queryKey: ["jobs", "approvals"], queryFn: () => api<{ items: Job[] }>("/api/jobs?status=awaiting_approval&scope=all&limit=50") });
  const budgets = useQuery({ queryKey: ["budgets"], queryFn: () => api<Budget[]>("/api/budgets"), enabled: isAdmin });
  const [nb, setNb] = useState({ scope: "global", scope_key: "", period: "monthly", limit: "50", mode: "block" });
  const [err, setErr] = useState("");
  const add = useMutation({
    mutationFn: () => api("/api/budgets", { method: "POST", body: { scope: nb.scope, scope_key: nb.scope_key, period: nb.period, limit_usd_micro: Math.round(Number(nb.limit) * 1_000_000), mode: nb.mode } }),
    onSuccess: () => { setErr(""); qc.invalidateQueries({ queryKey: ["budgets"] }); },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "Kaydedilemedi"),
  });
  const del = useMutation({ mutationFn: (id: string) => api(`/api/budgets/${id}`, { method: "DELETE" }), onSuccess: () => qc.invalidateQueries({ queryKey: ["budgets"] }) });

  const exportCsv = async () => {
    // erişim token'ı bellekte olduğundan api() üzerinden metin alıp indiriyoruz
    const text = await api<string>(`/api/costs/export.csv?group_by=${group}`);
    const url = URL.createObjectURL(new Blob([text], { type: "text/csv" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "maliyet.csv";
    a.click();
    URL.revokeObjectURL(url);
  };

  const card = (t: string, v: string, sub?: string) => (
    <div className="bg-card p-4"><div className="text-sm font-semibold text-muted">{t}</div><div className="wordmark mt-2 text-2xl tabular-nums">{v}</div>{sub && <div className="text-xs text-muted">{sub}</div>}</div>
  );
  return (
    <div className="h-full space-y-6 overflow-y-auto px-4 py-6 md:px-8">
      <h1 className="page-title">Maliyet</h1>
      <div className="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-line bg-line md:grid-cols-4">
        {card("Bugün", usd(ov.data?.today_usd_micro), "gerçek harcama")}
        {card("Bu ay", usd(ov.data?.month_usd_micro), "gerçek harcama")}
        {card("Bekleyen tahmin", usd(ov.data?.pending_estimate_usd_micro), "devam eden işler")}
        {card("Onay bekleyen", String(ov.data?.awaiting_approval ?? 0), ov.data?.approval_threshold_usd_micro ? `eşik ${usd(ov.data.approval_threshold_usd_micro)}` : "eşik kapalı")}
      </div>
      {isAdmin && ov.data && ov.data.providers.length > 0 && (
        <div className="card p-4">
          <h2 className="mb-2 text-base font-semibold">Sağlayıcı bakiyeleri</h2>
          <div className="flex flex-wrap gap-2">{ov.data.providers.map((p) => <span key={p.id} className={`chip ${p.low ? "!border-rose-500 !text-danger" : ""}`}>{p.id}: {usd(p.balance_usd_micro)}{p.low ? " · düşük" : ""}</span>)}</div>
        </div>
      )}
      {(pending.data?.items.length ?? 0) > 0 && (
        <div className="space-y-3">
          <h2 className="text-base font-semibold">Onay bekleyen işler</h2>
          <div className="grid gap-4 md:grid-cols-2">{pending.data!.items.map((j) => <div key={j.id} className="card space-y-2 p-3"><p className="text-sm font-semibold">{j.title}</p><JobResult job={j} compact /></div>)}</div>
        </div>
      )}
      <div className="card space-y-3 p-4">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-base font-semibold">Rapor</h2>
          <div className="seg no-scrollbar order-last w-full overflow-x-auto sm:order-none sm:ml-auto sm:w-auto" role="group" aria-label="Gruplama">{GROUPS.map(([k, l]) => <button key={k} aria-pressed={group === k} onClick={() => setGroup(k)}>{l}</button>)}</div>
          <button className="btn-ghost" onClick={exportCsv}>CSV</button>
        </div>
        <div className="overflow-x-auto"><table className="w-full min-w-[28rem] text-sm">
          <thead><tr className="text-left text-muted"><th className="py-2 font-semibold">Anahtar</th><th className="text-right">Gerçek</th><th className="text-right">Tahmin kaydı</th><th className="text-right">İş</th></tr></thead>
          <tbody>{rep.data?.rows.map((r) => <tr key={r.key} className="border-t border-line"><td className="py-1.5 font-mono">{r.key}</td><td className="text-right font-semibold">{usd(r.actual_usd_micro)}</td><td className="text-right text-muted">{usd(r.estimate_usd_micro)}</td><td className="text-right">{r.jobs}</td></tr>)}</tbody>
          <tfoot><tr className="border-t border-line font-bold"><td className="py-1.5">Toplam</td><td className="text-right">{usd(rep.data?.total_actual_usd_micro)}</td><td /><td /></tr></tfoot>
        </table></div>
      </div>
      {isAdmin && (
        <div className="card space-y-3 p-4">
          <h2 className="text-base font-semibold">Bütçeler</h2>
          <p className="text-xs text-muted"><b>block</b>: aşımda reddeder · <b>approve</b>: yönetici onayı ister · <b>warn</b>: yalnızca uyarır. Bekleyen tahminler de hesaba katılır.</p>
          <div className="grid grid-cols-2 items-end gap-2 sm:flex sm:flex-wrap">
            <select className="input sm:!w-28" value={nb.scope} onChange={(e) => setNb({ ...nb, scope: e.target.value })}>{["global", "user", "provider", "model"].map((s) => <option key={s}>{s}</option>)}</select>
            {nb.scope !== "global" && <input className="input sm:!w-48" placeholder={nb.scope === "user" ? "kullanıcı kimliği" : nb.scope === "provider" ? "muapi" : "model adı"} value={nb.scope_key} onChange={(e) => setNb({ ...nb, scope_key: e.target.value })} />}
            <select className="input sm:!w-28" value={nb.period} onChange={(e) => setNb({ ...nb, period: e.target.value })}>{["daily", "weekly", "monthly"].map((s) => <option key={s}>{s}</option>)}</select>
            <input className="input sm:!w-24" type="number" min="0" step="1" value={nb.limit} onChange={(e) => setNb({ ...nb, limit: e.target.value })} />
            <span className="pb-2 text-sm text-muted">USD</span>
            <select className="input sm:!w-28" value={nb.mode} onChange={(e) => setNb({ ...nb, mode: e.target.value })}>{["block", "approve", "warn"].map((s) => <option key={s}>{s}</option>)}</select>
            <button className="btn-primary" onClick={() => add.mutate()}>Ekle</button>
          </div>
          {err && <p className="text-xs text-danger">{err}</p>}
          <ul className="space-y-1 text-sm">{budgets.data?.map((b) => <li key={b.id} className="flex flex-wrap items-center justify-between gap-2 border-t border-line py-2"><span>{b.scope}{b.scope_key ? `:${b.scope_key}` : ""} · {b.period} · <b>{usd(b.limit_usd_micro)}</b> · {b.mode}</span><button className="btn-danger !py-0.5" onClick={() => del.mutate(b.id)}>Sil</button></li>)}</ul>
        </div>
      )}
    </div>
  );
}
