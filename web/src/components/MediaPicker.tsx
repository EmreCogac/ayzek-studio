// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api";
import type { Asset } from "../types";
import { Icon } from "./Icon";

const ACCEPT: Record<string, string> = { image: "image/*", video: "video/*", audio: "audio/*" };

export function AssetThumb({ asset, size = 40 }: { asset?: Asset; size?: number }) {
  if (!asset) return <div style={{ width: size, height: size }} className="animate-pulse rounded-lg bg-raised" />;
  const src = asset.thumbnail_url ?? undefined;
  return src ? (
    <img src={src} alt={asset.name} loading="lazy" style={{ width: size, height: size }} className="shrink-0 rounded-lg border border-line object-cover" />
  ) : (
    <div style={{ width: size, height: size }} className="flex shrink-0 items-center justify-center rounded-lg border border-line bg-raised text-muted" title={asset.name}><Icon name={asset.kind === "audio" ? "music" : "play"} size={Math.max(14, Math.round(size / 3))} /></div>
  );
}

function useAssets(ids: string[]) {
  return useQuery({
    queryKey: ["assets-by-id", ids.join(",")],
    queryFn: async () => Object.fromEntries(await Promise.all(ids.map(async (id) => [id, await api<Asset>(`/api/assets/${id}`).catch(() => undefined)]))) as Record<string, Asset | undefined>,
    enabled: ids.length > 0,
  });
}

/** Şema `x-field` ipucuna göre dosya alanı: yükle / kütüphaneden seç. Değer = asset kimliği (URL değil; ADR-0010). */
export function MediaPicker({ kind, multiple, max, value, onChange }: { kind: "image" | "video" | "audio"; multiple: boolean; max?: number; value: string | string[] | undefined; onChange: (v: string | string[] | undefined) => void }) {
  const ids = Array.isArray(value) ? value : value ? [value] : [];
  const assets = useAssets(ids);
  const qc = useQueryClient();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(0);
  const [err, setErr] = useState("");
  const [library, setLibrary] = useState(false);
  const lib = useQuery({ queryKey: ["library", kind], queryFn: () => api<{ items: Asset[] }>(`/api/assets?kind=${kind}&limit=30`), enabled: library });
  const limit = multiple ? max ?? 7 : 1;
  const set = (next: string[]) => onChange(multiple ? next : next[0]);
  const add = (id: string) => (ids.includes(id) ? null : set(multiple ? [...ids, id].slice(0, limit) : [id]));

  const upload = async (files: FileList | null) => {
    if (!files) return;
    setErr("");
    for (const f of Array.from(files).slice(0, limit - (multiple ? ids.length : 0))) {
      setBusy((b) => b + 1);
      try {
        const form = new FormData();
        form.append("file", f);
        const a = await api<Asset>("/api/assets", { method: "POST", form });
        qc.setQueryData(["assets-by-id", a.id], { [a.id]: a });
        add(a.id);
        // çoklu yüklemede state'i güncel tutmak için tek tek ekleme yeterli; sıradaki render ids'i yeniler
        ids.push(a.id);
      } catch (e) {
        setErr(e instanceof ApiError ? e.message : "Yükleme başarısız");
      } finally {
        setBusy((b) => b - 1);
      }
    }
    if (input.current) input.current.value = "";
  };

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        {ids.map((id) => (
          <div key={id} className="relative">
            <AssetThumb asset={assets.data?.[id]} size={56} />
            <button type="button" onClick={() => set(ids.filter((x) => x !== id))} className="absolute -right-1.5 -top-1.5 flex h-6 w-6 items-center justify-center rounded-full border border-line bg-card text-muted shadow hover:text-danger" aria-label="Dosyayı kaldır" title="Kaldır">
              <Icon name="close" size={12} />
            </button>
          </div>
        ))}
        {busy > 0 && <span className="animate-pulse text-xs text-muted" role="status">Yükleniyor…</span>}
        {ids.length < limit && (
          <>
            <button type="button" className="btn-ghost" onClick={() => input.current?.click()}><Icon name="upload" size={15} />Dosya yükle</button>
            <button type="button" className="btn-ghost" aria-expanded={library} onClick={() => setLibrary((v) => !v)}><Icon name="library" size={15} />Kütüphaneden seç</button>
          </>
        )}
        <input ref={input} type="file" hidden multiple={multiple} accept={ACCEPT[kind]} onChange={(e) => upload(e.target.files)} />
      </div>
      {err && <p className="text-xs text-danger" role="alert">{err}</p>}
      {library && (
        <div className="flex max-h-44 flex-wrap gap-2 overflow-auto rounded-lg border border-line bg-page p-2">
          {lib.isLoading && <span className="text-xs text-muted">Yükleniyor…</span>}
          {lib.data?.items.length === 0 && <span className="text-xs text-muted">Kütüphanede bu türde dosya yok. Önce bir dosya yükleyin.</span>}
          {lib.data?.items.map((a) => (
            <button type="button" key={a.id} title={a.name} aria-label={a.name} className="rounded-lg hover:ring-2 hover:ring-primary" onClick={() => { qc.setQueryData(["assets-by-id", a.id], { [a.id]: a }); add(a.id); setLibrary(false); }}>
              <AssetThumb asset={a} size={56} />
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
