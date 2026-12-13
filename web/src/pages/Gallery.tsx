// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Galeri: legacy "Üretimlerim" (docs/legacy-ux.md U11) — kart ızgarası + ayrıntı modalı + indirme (kendi depomuzdan).
import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { api, ApiError, usd } from "../api";
import { fmtDate } from "../hooks";
import { AssetThumb } from "../components/MediaPicker";
import { Icon } from "../components/Icon";
import { Media, StatusIcon } from "../components/JobView";
import { STATUS_TR, type Job } from "../types";

/** Satır yüksekliği sabit, genişlik çıktının oranından: hiçbir kare kırpılmaz. */
const tile = (r: number) => ({ flexGrow: r, flexBasis: `${r * 13}rem`, aspectRatio: r });

export function Gallery() {
  const nav = useNavigate();
  const [open, setOpen] = useState<Job | null>(null);
  const [busy, setBusy] = useState("");
  const [msg, setMsg] = useState("");
  // Son kareden devam et: kareyi çıkar → Çalışma Alanı formuna başlangıç görseli olarak koy (SPEC 7)
  const continueFrame = async (a: { id: string }) => {
    setBusy("frame"); setMsg("");
    try {
      const r = await api<{ frame: { id: string }; model: { id: string } | null; image_field: string | null }>(`/api/assets/${a.id}/last-frame`, { method: "POST", body: {} });
      nav(`/?${r.model ? `model=${r.model.id}&` : ""}frame=${r.frame.id}&field=${r.image_field ?? "image_url"}`);
    } catch (e) { setMsg(e instanceof ApiError ? e.message : "Başarısız"); } finally { setBusy(""); }
  };
  const extend = async (a: { id: string }) => {
    const prompt = window.prompt("Uzatma için yönerge (isteğe bağlı)", "") ?? undefined;
    setBusy("extend"); setMsg("");
    try { await api("/api/actions/extend", { method: "POST", body: { asset_id: a.id, prompt: prompt || undefined } }); nav("/"); }
    catch (e) { setMsg(e instanceof ApiError ? e.message : "Başarısız"); } finally { setBusy(""); }
  };
  const jobs = useQuery({ queryKey: ["jobs", "gallery"], queryFn: () => api<{ items: Job[] }>("/api/jobs?status=completed&limit=200") });
  const items = (jobs.data?.items ?? []).filter((j) => j.outputs.length > 0);
  const closeRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    closeRef.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);
  return (
    <div className="h-full overflow-y-auto px-4 py-6 md:px-8 md:py-8">
      <header className="mx-auto mb-6 flex max-w-7xl flex-wrap items-end justify-between gap-4">
        <div className="space-y-1">
          <h1 className="page-title">Galeri</h1>
          <p className="max-w-xl text-sm text-muted">Üretimleriniz kendi depolamamızda saklanır; sağlayıcı bağlantılarının süresi dolsa da kaybolmaz.</p>
        </div>
        <button className="btn-primary btn-lg" onClick={() => nav("/")}><Icon name="plus" size={16} />Yeni üretim</button>
      </header>
      <div className="mx-auto flex max-w-7xl flex-wrap gap-2 after:grow-[1000] after:content-['']">
        {jobs.isLoading && [0.56, 1.78, 1, 0.56, 1.78].map((r, i) => <div key={i} className="animate-pulse rounded-lg bg-card" style={tile(r)} />)}
        {items.map((j) => {
          const o = j.outputs[0];
          return (
            <button key={j.id} onClick={() => setOpen(j)} aria-label={`${j.title || "Üretim"} ayrıntılarını aç`} className="group relative overflow-hidden rounded-lg bg-card text-left" style={tile(o.width && o.height ? o.width / o.height : 3 / 4)}>
              {o.kind === "video" ? <video src={o.url} poster={o.thumbnail_url ?? undefined} className="h-full w-full object-cover" muted loop playsInline preload="metadata" onMouseEnter={(e) => e.currentTarget.play().catch(() => {})} onMouseLeave={(e) => { e.currentTarget.pause(); }} /> : o.kind === "image" ? <img src={o.url} loading="lazy" className="h-full w-full object-cover" alt="" /> : <div className="flex h-full items-center justify-center text-muted"><Icon name="music" size={32} /></div>}
              <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/85 to-transparent p-2.5 pt-10 opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100 pointer-coarse:opacity-100">
                <p className="line-clamp-2 text-sm font-medium text-white">{j.title}</p>
                <p className="mt-0.5 truncate text-xs text-white/75">{j.model_name}, {usd(j.cost_actual_usd_micro)}</p>
              </div>
            </button>
          );
        })}
        {!jobs.isLoading && items.length === 0 && (
          <div className="w-full space-y-3 py-24 text-center">
            <h2 className="text-xl font-semibold">Galeri henüz boş</h2>
            <p className="text-sm text-muted">Tamamlanan üretimler burada görünür.</p>
            <button className="btn-primary btn-lg" onClick={() => nav("/")}>İlk üretimi başlat</button>
          </div>
        )}
      </div>
      {open && (
        <div className="fixed inset-0 z-50 flex items-stretch justify-center bg-black/80 sm:items-center sm:p-6" onClick={() => setOpen(null)}>
          <div role="dialog" aria-modal="true" aria-label="Üretim ayrıntıları" className="card relative flex h-full w-full max-w-5xl flex-col overflow-hidden !rounded-none md:flex-row sm:h-auto sm:max-h-[90vh] sm:!rounded-2xl" onClick={(e) => e.stopPropagation()}>
            <div className="flex h-[42%] shrink-0 items-center justify-center bg-black md:h-auto md:min-h-[24rem] md:w-3/5">{open.outputs[0] && <Media a={open.outputs[0]} className="max-h-full w-full object-contain" />}</div>
            <div className="flex min-h-0 flex-1 flex-col overflow-y-auto p-5 md:p-6">
              <div className="flex-1 space-y-5">
                <div className="pr-10"><h2 className="mb-1 text-xs font-semibold text-muted">İstem</h2><p className="text-sm leading-relaxed">{open.title}</p></div>
                <dl className="grid grid-cols-2 gap-x-4 gap-y-3 border-t border-line pt-4 text-sm">
                  <div><dt className="text-xs text-muted">Model</dt><dd className="break-words font-semibold">{open.model_name}</dd></div>
                  <div><dt className="text-xs text-muted">Tarih</dt><dd className="font-semibold">{fmtDate(open.created_at)}</dd></div>
                  <div><dt className="text-xs text-muted">Maliyet</dt><dd className="font-semibold">{usd(open.cost_actual_usd_micro)}</dd></div>
                  <div><dt className="text-xs text-muted">Durum</dt><dd className="flex items-center gap-1.5 font-semibold"><StatusIcon status={open.status} />{STATUS_TR[open.status] ?? open.status}</dd></div>
                  {[["aspect_ratio", "En-boy oranı"], ["duration", "Süre"], ["resolution", "Çözünürlük"]].map(([k, l]) => open.input.raw?.[k] !== undefined && <div key={k}><dt className="text-xs text-muted">{l}</dt><dd className="font-semibold">{String(open.input.raw[k])}{k === "duration" ? " sn" : ""}</dd></div>)}
                </dl>
                {open.inputs.length > 0 && <div className="border-t border-line pt-4"><h3 className="mb-2 text-xs font-semibold text-muted">Kaynak dosyalar</h3><div className="flex flex-wrap gap-2">{open.inputs.map((a) => <AssetThumb key={a.id} asset={a} size={56} />)}</div></div>}
              </div>
              {msg && <p className="mt-3 text-xs text-danger" role="alert">{msg}</p>}
              {open.outputs[0]?.kind === "video" && (
                <div className="mt-5 grid grid-cols-1 gap-2 sm:grid-cols-3">
                  <button className="btn-ghost" disabled={!!busy} onClick={() => continueFrame(open.outputs[0])}>{busy === "frame" ? "Hazırlanıyor…" : "Son kareden devam et"}</button>
                  <button className="btn-ghost" disabled={!!busy} onClick={() => extend(open.outputs[0])}>{busy === "extend" ? "Gönderiliyor…" : "Videoyu uzat"}</button>
                  <button className="btn-ghost" onClick={() => nav(`/editor?add=${open.outputs[0].id}`)}>Editöre ekle</button>
                </div>
              )}
              <a className="btn-primary btn-lg mt-3" href={open.outputs[0]?.url} download target="_blank" rel="noreferrer"><Icon name="download" size={16} />İndir</a>
            </div>
            <button ref={closeRef} className="btn-ghost btn-icon absolute right-3 top-3 bg-card/90 backdrop-blur" aria-label="Kapat" onClick={() => setOpen(null)}><Icon name="close" size={16} /></button>
          </div>
        </div>
      )}
    </div>
  );
}
