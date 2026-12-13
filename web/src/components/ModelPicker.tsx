// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, usd } from "../api";
import { useDebounced } from "../hooks";
import { Icon } from "./Icon";
import type { Facets, Model } from "../types";

const TIER_TR: Record<string, string> = { best: "En iyi", balanced: "Dengeli", fast: "Hızlı", budget: "Ekonomik", unknown: "Belirsiz" };

export function useModels(params: Record<string, string>) {
  const qs = new URLSearchParams(Object.entries(params).filter(([, v]) => v)).toString();
  return useQuery({ queryKey: ["models", qs], queryFn: () => api<{ items: Model[]; total: number }>(`/api/models?limit=120&${qs}`) });
}

export function ModelBrowser({ onPick, selected, capability }: { onPick: (m: Model) => void; selected?: string; capability?: string }) {
  const [q, setQ] = useState("");
  const [category, setCategory] = useState("");
  const [cap, setCap] = useState(capability ?? "");
  const [tier, setTier] = useState("");
  const [maxCost, setMaxCost] = useState("");
  const dq = useDebounced(q, 250);
  const facets = useQuery({ queryKey: ["facets"], queryFn: () => api<Facets>("/api/models/facets") });
  const models = useModels({ q: dq, category, capability: cap, tier, max_cost_usd_micro: maxCost ? String(Math.round(Number(maxCost) * 1_000_000)) : "" });
  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center">
        <input className="input col-span-2 sm:!w-64" type="search" aria-label="Model ara" placeholder="Model ara…" value={q} onChange={(e) => setQ(e.target.value)} />
        <select className="input sm:!w-44" aria-label="Kategori" value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="">Tüm kategoriler</option>
          {facets.data?.categories.map((c) => <option key={c.value} value={c.value}>{c.value} ({c.count})</option>)}
        </select>
        {!capability && (
          <select className="input sm:!w-44" aria-label="Yetenek" value={cap} onChange={(e) => setCap(e.target.value)}>
            <option value="">Tüm yetenekler</option>
            {facets.data?.capabilities.map((c) => <option key={c.value} value={c.value}>{c.value} ({c.count})</option>)}
          </select>
        )}
        <select className="input sm:!w-36" aria-label="Kalite" value={tier} onChange={(e) => setTier(e.target.value)}>
          <option value="">Tüm kalite</option>
          {facets.data?.tiers.map((c) => <option key={c.value} value={c.value}>{TIER_TR[c.value] ?? c.value} ({c.count})</option>)}
        </select>
        <input className="input sm:!w-32" type="number" inputMode="decimal" step="0.01" min="0" aria-label="En yüksek maliyet (USD)" placeholder="En çok $" value={maxCost} onChange={(e) => setMaxCost(e.target.value)} />
        <span className="self-center text-xs text-muted" role="status">{models.data ? `${models.data.total} model` : "Yükleniyor…"}</span>
      </div>
      <div className="grid min-h-0 flex-1 auto-rows-min grid-cols-1 gap-3 overflow-y-auto pb-2 sm:grid-cols-2 xl:grid-cols-3">
        {models.data?.items.map((m) => (
          <button key={m.id} onClick={() => onPick(m)} aria-pressed={selected === m.id} className={`card flex flex-col gap-2 p-4 text-left transition-colors hover:bg-raised ${selected === m.id ? "!border-primary bg-primary/10" : ""}`}>
            <span className="flex items-start justify-between gap-2">
              <span className="font-semibold leading-snug">{m.display_name}</span>
              <span className="chip shrink-0">{TIER_TR[m.quality_tier] ?? m.quality_tier}</span>
            </span>
            <span className="line-clamp-2 text-xs leading-relaxed text-muted">{m.description}</span>
            <span className="mt-auto flex flex-wrap items-center gap-1.5 pt-1">
              <span className="chip">{m.category}</span>
              {m.capabilities.slice(0, 2).map((c) => <span key={c} className="chip">{c}</span>)}
              {m.coming_soon && <span className="chip !border-warn/50 text-warn">yakında</span>}
              <span className="ml-auto text-sm font-semibold tabular-nums">{m.estimate_supported ? "≈ " : ""}{usd(m.list_cost_usd_micro)}</span>
            </span>
          </button>
        ))}
        {models.data?.items.length === 0 && <p className="col-span-full py-10 text-center text-sm text-muted">Bu filtrelerle eşleşen model yok. Filtreleri gevşetmeyi deneyin.</p>}
      </div>
    </div>
  );
}

export function ModelPickerModal({ onClose, onPick, selected, capability }: { onClose: () => void; onPick: (m: Model) => void; selected?: string; capability?: string }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-50 flex items-stretch justify-center bg-black/60 backdrop-blur-sm sm:items-center sm:p-4" onClick={onClose}>
      <div role="dialog" aria-modal="true" aria-label="Model seç" className="card flex h-full w-full max-w-6xl flex-col !rounded-none p-4 shadow-2xl sm:h-[85vh] sm:!rounded-2xl sm:p-5" onClick={(e) => e.stopPropagation()}>
        <div className="mb-3 flex items-center justify-between gap-2">
          <h2 className="text-lg font-semibold">Model seçin</h2>
          <button className="btn-ghost btn-icon" aria-label="Kapat" onClick={onClose}><Icon name="close" size={16} /></button>
        </div>
        <ModelBrowser selected={selected} capability={capability} onPick={(m) => { if (!m.coming_soon) { onPick(m); onClose(); } }} />
      </div>
    </div>
  );
}
