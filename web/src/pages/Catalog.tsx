// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { api, usd } from "../api";
import { Icon } from "../components/Icon";
import { ModelBrowser } from "../components/ModelPicker";
import type { Model, Schema } from "../types";

export function Catalog() {
  const nav = useNavigate();
  const [m, setM] = useState<Model | null>(null);
  const detail = useQuery({ queryKey: ["model", m?.id], queryFn: () => api<{ form_schema: Schema | null; schema_version: number | null }>(`/api/models/${m!.id}`), enabled: !!m });
  const props = (detail.data?.form_schema?.properties ?? {}) as Record<string, Schema>;
  return (
    <div className="flex h-full gap-4 p-4 md:p-6">
      <div className="flex min-w-0 flex-1 flex-col gap-4">
        <h1 className="page-title">Modeller</h1>
        <div className="min-h-0 flex-1"><ModelBrowser onPick={setM} selected={m?.id} /></div>
      </div>
      {m && <div className="fixed inset-0 z-40 bg-black/50 lg:hidden" onClick={() => setM(null)} aria-hidden="true" />}
      {m && (
        <aside aria-label="Model ayrıntıları" className="card fixed inset-x-0 bottom-0 z-50 max-h-[85dvh] space-y-4 overflow-y-auto !rounded-b-none p-5 shadow-2xl lg:static lg:z-auto lg:max-h-none lg:w-96 lg:shrink-0 lg:!rounded-xl lg:shadow-none">
          <div className="flex items-start justify-between gap-2">
            <h2 className="text-lg font-semibold leading-snug">{m.display_name}</h2>
            <button className="btn-ghost btn-icon shrink-0" aria-label="Ayrıntıları kapat" onClick={() => setM(null)}><Icon name="close" size={16} /></button>
          </div>
          <p className="text-sm leading-relaxed text-muted">{m.description}</p>
          <div className="flex flex-wrap gap-1.5"><span className="chip">{m.provider_id}</span><span className="chip">{m.category}</span>{m.capabilities.map((c) => <span key={c} className="chip">{c}</span>)}</div>
          <p className="text-sm">Liste maliyeti: <b>{usd(m.list_cost_usd_micro)}</b>{m.dynamic_pricing ? <span className="text-muted"> (dinamik: göndermeden önce tahmin alınır)</span> : ""}</p>
          <div>
            <h3 className="mb-2 text-sm font-semibold">Form alanları <span className="font-normal text-muted">(şema v{detail.data?.schema_version ?? "?"})</span></h3>
            <ul className="text-sm">
              {Object.entries(props).map(([k, d]) => (
                <li key={k} className="flex justify-between gap-3 border-b border-line/60 py-1.5"><span className="min-w-0 break-words font-medium">{k}</span><span className="shrink-0 text-xs text-muted">{String(d.type)}{d["x-field"] ? ` · ${d["x-field"]}` : ""}{Array.isArray(d.enum) ? ` · ${d.enum.length} seçenek` : ""}</span></li>
              ))}
            </ul>
          </div>
          <button className="btn-primary btn-lg w-full" disabled={m.coming_soon} onClick={() => nav(`/?model=${m.id}`)}>{m.coming_soon ? "Yakında" : "Bu modelle üret"}</button>
        </aside>
      )}
    </div>
  );
}
