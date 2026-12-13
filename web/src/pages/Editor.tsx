// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Sahne editörü (SPEC 7): sahneler, kırpma/hız/ters/ses, geçişler, çıktı ayarları, müzik, metin/logo katmanı, render + önizleme.
import { useEffect, useMemo, useRef, useState } from "react";
import { Link, Route, Routes, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError } from "../api";
import { Icon } from "../components/Icon";
import { AssetThumb } from "../components/MediaPicker";
import { Media } from "../components/JobView";
import { fmtDate, fmtDuration, useDebounced } from "../hooks";
import type { Asset, Job } from "../types";

const TRANSITIONS: [string, string][] = [["none", "Kesme"], ["fade", "Solma"], ["fadeblack", "Siyaha solma"], ["fadewhite", "Beyaza solma"], ["dissolve", "Eritme"], ["wipeleft", "Sola silme"], ["wiperight", "Sağa silme"], ["slideleft", "Sola kaydır"], ["slideright", "Sağa kaydır"], ["smoothleft", "Yumuşak sola"], ["circleopen", "Daire açıl"], ["circleclose", "Daire kapan"], ["zoomin", "Yakınlaş"], ["pixelize", "Pikselleş"]];

interface Scene { asset_id: string; source_job_id?: string | null; trim_in_ms: number; trim_out_ms: number | null; reverse: boolean; speed: number; volume: number; muted: boolean; transition: string; transition_ms: number }
interface Music { asset_id: string; volume: number; fade_in_ms: number; fade_out_ms: number; ducking: boolean }
type Overlay = { kind: "text"; text: string; start_ms: number; end_ms: number; position: string; size_pct: number; color: string } | { kind: "logo"; asset_id: string; start_ms: number; end_ms: number; position: string; width_pct: number };
interface Doc { name: string; output: { aspect: string; fit: string; fit_color: string; short_side: number; fps: number }; music: Music | null; scenes: Scene[]; overlays: Overlay[] }
interface ProjectResp { project: { id: string; name: string; status: string }; doc: Doc; assets: Asset[] }
interface RenderRow { id: string; job_id: string; profile: string; status: string | null; created_at: string; output: Asset | null }

/** Sunucudaki `media::offsets::plan` ile aynı formül (SPEC: süre = Σ sahne − Σ geçiş). */
export function planTotal(durs: number[], trans: number[]): number {
  if (durs.length === 0) return 0;
  let running = durs[0];
  for (let i = 1; i < durs.length; i++) {
    const t = Math.max(0, Math.min(trans[i - 1] ?? 0, Math.floor(durs[i - 1] / 2), Math.floor(durs[i] / 2)));
    running = running + durs[i] - t;
  }
  return running;
}

export function sceneMs(src: number, s: Scene): number {
  const end = Math.min(s.trim_out_ms ?? src, src);
  return Math.round(Math.max(0, end - Math.max(0, s.trim_in_ms)) / s.speed);
}

export function Editor() {
  return (
    <Routes>
      <Route index element={<ProjectList />} />
      <Route path=":id" element={<ProjectEditor />} />
    </Routes>
  );
}

function ProjectList() {
  const nav = useNavigate();
  const [sp] = useSearchParams();
  const qc = useQueryClient();
  const q = useQuery({ queryKey: ["edit-projects"], queryFn: () => api<{ id: string; name: string; status: string; updated_at: string }[]>("/api/edit-projects") });
  const add = sp.get("add");
  const create = useMutation({
    mutationFn: async (name: string) => {
      const p = await api<{ id: string }>("/api/edit-projects", { method: "POST", body: { name } });
      if (add) await api(`/api/edit-projects/${p.id}`, { method: "PUT", body: { name, scenes: [{ asset_id: add }] } });
      return p;
    },
    onSuccess: (p) => { qc.invalidateQueries({ queryKey: ["edit-projects"] }); nav(`/editor/${p.id}`); },
  });
  const [name, setName] = useState("");
  return (
    <div className="h-full overflow-y-auto px-4 py-6 md:px-8">
      <h1 className="page-title mb-4">Sahne editörü</h1>
      {add && <p className="mb-3 text-sm text-accent">Seçtiğiniz video yeni projeye ilk sahne olarak eklenecek.</p>}
      <div className="mb-6 flex flex-col gap-2 sm:flex-row">
        <input className="input sm:!w-72" aria-label="Yeni proje adı" placeholder="Yeni proje adı" value={name} onChange={(e) => setName(e.target.value)} />
        <button className="btn-primary" disabled={!name.trim()} onClick={() => create.mutate(name.trim())}>Proje oluştur</button>
      </div>
      <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        {q.data?.map((p) => (
          <Link key={p.id} to={`/editor/${p.id}`} className="card p-4 hover:bg-card-hover">
            <div className="text-sm font-bold">{p.name}</div>
            <div className="mt-1 flex gap-2 text-xs text-muted"><span className="chip">{p.status}</span><span>{fmtDate(p.updated_at)}</span></div>
          </Link>
        ))}
        {q.data?.length === 0 && <p className="text-sm text-muted">Henüz proje yok. Videoları birleştirmek, geçiş ve müzik eklemek için yukarıdan bir proje oluşturun.</p>}
      </div>
    </div>
  );
}

function Num({ value, onChange, min, max, step = 1, w = "!w-20" }: { value: number; onChange: (v: number) => void; min?: number; max?: number; step?: number; w?: string }) {
  return <input type="number" className={`input ${w}`} min={min} max={max} step={step} value={Number.isFinite(value) ? value : 0} onChange={(e) => onChange(Number(e.target.value))} />;
}

function ProjectEditor() {
  const { id } = useParams();
  const qc = useQueryClient();
  const res = useQuery({ queryKey: ["edit-project", id], queryFn: () => api<ProjectResp>(`/api/edit-projects/${id}`) });
  const [doc, setDoc] = useState<Doc | null>(null);
  const [assetMap, setAssetMap] = useState<Record<string, Asset>>({});
  const [saveState, setSaveState] = useState<"saved" | "saving" | "error">("saved");
  const [err, setErr] = useState("");
  const loaded = useRef(false);
  useEffect(() => {
    if (res.data && !loaded.current) {
      loaded.current = true;
      setDoc(res.data.doc);
    }
    if (res.data) setAssetMap((m) => ({ ...m, ...Object.fromEntries(res.data.assets.map((a) => [a.id, a])) }));
  }, [res.data]);

  // otomatik kaydet (800 ms debounce)
  const dDoc = useDebounced(doc, 800);
  const lastSaved = useRef<string>("");
  useEffect(() => {
    if (!dDoc || !loaded.current) return;
    const j = JSON.stringify(dDoc);
    if (lastSaved.current === "") { lastSaved.current = JSON.stringify(res.data?.doc ?? dDoc); }
    if (j === lastSaved.current) return;
    setSaveState("saving");
    api(`/api/edit-projects/${id}`, { method: "PUT", body: dDoc })
      .then(() => { lastSaved.current = j; setSaveState("saved"); setErr(""); })
      .catch((e) => { setSaveState("error"); setErr(e instanceof ApiError ? `${e.message}${Array.isArray(e.details) ? ": " + (e.details as string[]).join("; ") : ""}` : "Kaydedilemedi"); });
  }, [dDoc, id, res.data]);

  const library = useQuery({ queryKey: ["library", "video", "editor"], queryFn: () => api<{ items: Asset[] }>("/api/assets?kind=video&limit=100") });
  const audioLib = useQuery({ queryKey: ["library", "audio", "editor"], queryFn: () => api<{ items: Asset[] }>("/api/assets?kind=audio&limit=50") });
  const imageLib = useQuery({ queryKey: ["library", "image", "editor"], queryFn: () => api<{ items: Asset[] }>("/api/assets?kind=image&limit=50") });
  useEffect(() => {
    const all = [...(library.data?.items ?? []), ...(audioLib.data?.items ?? []), ...(imageLib.data?.items ?? [])];
    if (all.length) setAssetMap((m) => ({ ...m, ...Object.fromEntries(all.map((a) => [a.id, a])) }));
  }, [library.data, audioLib.data, imageLib.data]);

  const renders = useQuery({ queryKey: ["renders", id], queryFn: () => api<RenderRow[]>(`/api/edit-projects/${id}/renders`), refetchInterval: (q) => (q.state.data?.some((r) => r.status && !["completed", "failed", "cancelled"].includes(r.status)) ? 1500 : false) });
  const activeJob = renders.data?.find((r) => r.status && !["completed", "failed", "cancelled"].includes(r.status));
  const jobDetail = useQuery({
    queryKey: ["jobs", "render-progress", activeJob?.job_id],
    queryFn: () => api<{ job: Job; events: { detail: { progress?: number } }[] }>(`/api/jobs/${activeJob!.job_id}`),
    enabled: !!activeJob,
    refetchInterval: 1000,
  });
  const progress = jobDetail.data ? Math.max(0, ...jobDetail.data.events.map((e) => e.detail.progress ?? 0)) : 0;

  const render = useMutation({
    mutationFn: async (profile: string) => {
      if (doc) await api(`/api/edit-projects/${id}`, { method: "PUT", body: doc });
      lastSaved.current = JSON.stringify(doc);
      return api(`/api/edit-projects/${id}/render`, { method: "POST", body: { profile } });
    },
    onSuccess: () => { setErr(""); qc.invalidateQueries({ queryKey: ["renders", id] }); },
    onError: (e) => setErr(e instanceof ApiError ? e.message : "Render başlatılamadı"),
  });
  const done = renders.data?.find((r) => r.status === "completed" && r.output);

  const total = useMemo(() => {
    if (!doc) return 0;
    const durs = doc.scenes.map((s) => sceneMs(assetMap[s.asset_id]?.duration_ms ?? 0, s));
    const trans = doc.scenes.slice(0, -1).map((s) => (s.transition === "none" ? 0 : s.transition_ms));
    return planTotal(durs, trans);
  }, [doc, assetMap]);

  if (!doc) return <div className="p-6 text-sm text-muted" role="status">{res.isError ? "Proje bulunamadı." : "Yükleniyor…"}</div>;
  const set = (p: Partial<Doc>) => setDoc({ ...doc, ...p });
  const setScene = (i: number, p: Partial<Scene>) => set({ scenes: doc.scenes.map((s, k) => (k === i ? { ...s, ...p } : s)) });
  const move = (i: number, d: number) => {
    const j = i + d;
    if (j < 0 || j >= doc.scenes.length) return;
    const sc = [...doc.scenes];
    [sc[i], sc[j]] = [sc[j], sc[i]];
    set({ scenes: sc });
  };
  const addScene = (a: Asset) => set({ scenes: [...doc.scenes, { asset_id: a.id, source_job_id: a.source_job_id, trim_in_ms: 0, trim_out_ms: null, reverse: false, speed: 1, volume: 1, muted: false, transition: "none", transition_ms: 500 }] });
  const out = doc.output;

  return (
    <div className="flex h-full min-h-0 flex-col overflow-y-auto lg:flex-row lg:overflow-hidden">
      <div className="min-w-0 flex-1 space-y-3 p-4 lg:overflow-y-auto">
        <div className="flex flex-wrap items-center gap-2">
          <Link to="/editor" className="btn-ghost">Projeler</Link>
          <input className="input order-last min-w-0 basis-full font-semibold sm:order-none sm:basis-auto sm:!w-64" aria-label="Proje adı" value={doc.name} onChange={(e) => set({ name: e.target.value })} />
          <span className="chip" title="Toplam süre = sahneler − geçişler">Toplam {fmtDuration(total)}</span>
          <span className={`text-xs ${saveState === "error" ? "text-danger" : "text-muted"}`}>{saveState === "saving" ? "Kaydediliyor…" : saveState === "error" ? "Kaydedilemedi" : "Kaydedildi"}</span>
          <span className="flex w-full gap-2 sm:ml-auto sm:w-auto">
            <button className="btn-ghost flex-1 sm:flex-none" disabled={doc.scenes.length === 0 || render.isPending} onClick={() => render.mutate("preview")}>Önizleme (480p)</button>
            <button className="btn-primary flex-1 sm:flex-none" disabled={doc.scenes.length === 0 || render.isPending} onClick={() => render.mutate("final")}>Render al</button>
          </span>
        </div>
        {err && <p className="text-xs text-danger">{err}</p>}
        {activeJob && (
          <div className="card p-3 text-sm">
            Render sürüyor ({activeJob.profile}) — %{Math.round(progress * 100)}
            <div className="mt-1 h-1.5 overflow-hidden rounded bg-card-hover"><div className="h-full bg-primary transition-all" style={{ width: `${Math.round(progress * 100)}%` }} /></div>
          </div>
        )}

        {doc.scenes.length === 0 && <p className="card p-6 text-center text-sm text-muted">Henüz sahne yok. Kütüphaneden bir video seçerek başlayın.</p>}
        {doc.scenes.map((s, i) => {
          const a = assetMap[s.asset_id];
          const src = a?.duration_ms ?? 0;
          return (
            <div key={i}>
              <div className="card flex items-start gap-3 p-3">
                <AssetThumb asset={a} size={72} />
                <div className="min-w-0 flex-1 space-y-2">
                  <div className="flex flex-wrap items-center gap-2 text-sm"><b className="min-w-0 max-w-full truncate">{i + 1}. {a?.name ?? "…"}</b><span className="chip">{fmtDuration(sceneMs(src, s))}</span>{a?.width && <span className="chip">{a.width}×{a.height}</span>}{a && !a.has_audio && <span className="chip !border-warn/50 text-warn">sessiz</span>}</div>
                  <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-xs text-muted">
                    <label className="flex items-center gap-1">Başlangıç (sn)<Num value={s.trim_in_ms / 1000} min={0} step={0.1} onChange={(v) => setScene(i, { trim_in_ms: Math.max(0, Math.round(v * 1000)) })} /></label>
                    <label className="flex items-center gap-1">Bitiş (sn)<Num value={(s.trim_out_ms ?? src) / 1000} min={0.2} step={0.1} onChange={(v) => setScene(i, { trim_out_ms: Math.round(v * 1000) >= src ? null : Math.round(v * 1000) })} /></label>
                    <label className="flex items-center gap-1">Hız<select className="input !w-20" value={s.speed} onChange={(e) => setScene(i, { speed: Number(e.target.value) })}>{[0.5, 0.75, 1, 1.25, 1.5, 2].map((v) => <option key={v} value={v}>{v}×</option>)}</select></label>
                    <label className="flex items-center gap-1">Ses<input type="range" min={0} max={2} step={0.05} value={s.volume} onChange={(e) => setScene(i, { volume: Number(e.target.value) })} /></label>
                    <label className="flex items-center gap-1"><input type="checkbox" checked={s.muted} onChange={(e) => setScene(i, { muted: e.target.checked })} />Sessiz</label>
                    <label className="flex items-center gap-1"><input type="checkbox" checked={s.reverse} onChange={(e) => setScene(i, { reverse: e.target.checked })} />Ters</label>
                  </div>
                </div>
                <div className="flex flex-col gap-1">
                  <button className="btn-ghost btn-icon !min-h-8 !w-8" aria-label="Sahneyi yukarı taşı" disabled={i === 0} onClick={() => move(i, -1)}><Icon name="up" size={15} /></button>
                  <button className="btn-ghost btn-icon !min-h-8 !w-8" aria-label="Sahneyi aşağı taşı" disabled={i === doc.scenes.length - 1} onClick={() => move(i, 1)}><Icon name="down" size={15} /></button>
                  <button className="btn-danger btn-icon !min-h-8 !w-8" aria-label="Sahneyi sil" onClick={() => set({ scenes: doc.scenes.filter((_, k) => k !== i) })}><Icon name="trash" size={15} /></button>
                </div>
              </div>
              {i < doc.scenes.length - 1 && (
                <div className="flex flex-wrap items-center justify-center gap-2 py-2 text-xs text-muted">
                  <span>Geçiş</span>
                  <select className="input !w-44" aria-label="Geçiş türü" value={s.transition} onChange={(e) => setScene(i, { transition: e.target.value, transition_ms: s.transition_ms || 500 })}>{TRANSITIONS.map(([k, l]) => <option key={k} value={k}>{l}</option>)}</select>
                  {s.transition !== "none" && <><Num value={s.transition_ms} min={200} max={1500} step={50} w="!w-24" onChange={(v) => setScene(i, { transition_ms: Math.max(200, Math.min(1500, Math.round(v))) })} /><span>ms</span></>}
                </div>
              )}
            </div>
          );
        })}

        {renders.data && renders.data.length > 0 && (
          <div className="card space-y-3 p-4">
            <h3 className="text-base font-semibold">Render geçmişi</h3>
            {done?.output && <div className="max-w-xl"><Media a={done.output} className="w-full rounded" /><a className="btn-ghost mt-2" href={done.output.url} download target="_blank" rel="noreferrer">İndir</a></div>}
            <ul className="space-y-1 text-xs text-muted">{renders.data.map((r) => <li key={r.id}>{fmtDate(r.created_at)} · {r.profile} · {r.status}</li>)}</ul>
          </div>
        )}
      </div>

      <aside className="w-full shrink-0 space-y-5 border-t border-line bg-card p-4 text-sm lg:w-80 lg:overflow-y-auto lg:border-l lg:border-t-0 xl:w-96">
        <section className="space-y-3">
          <h3 className="text-base font-semibold">Çıktı ayarları</h3>
          <div className="grid grid-cols-2 gap-2">
            <label>Oran<select className="input" value={out.aspect} onChange={(e) => set({ output: { ...out, aspect: e.target.value } })}>{["16:9", "9:16", "1:1", "4:5"].map((v) => <option key={v}>{v}</option>)}</select></label>
            <label>Çözünürlük<select className="input" value={out.short_side} onChange={(e) => set({ output: { ...out, short_side: Number(e.target.value) } })}>{[720, 1080].map((v) => <option key={v} value={v}>{v}p</option>)}</select></label>
            <label>Sığdırma<select className="input" value={out.fit} onChange={(e) => set({ output: { ...out, fit: e.target.value } })}><option value="pad-blur">Bulanık dolgu</option><option value="pad-color">Renkli dolgu</option><option value="crop">Kırp</option></select></label>
            {out.fit === "pad-color" && <label>Renk<input className="input" value={out.fit_color} maxLength={6} onChange={(e) => set({ output: { ...out, fit_color: e.target.value.replace(/[^0-9a-fA-F]/g, "") } })} /></label>}
          </div>
        </section>

        <section className="space-y-3">
          <h3 className="text-base font-semibold">Müzik</h3>
          {doc.music ? (
            <div className="space-y-2">
              <div className="flex items-center gap-2"><AssetThumb asset={assetMap[doc.music.asset_id]} size={32} /><span className="truncate">{assetMap[doc.music.asset_id]?.name}</span><button className="btn-danger btn-icon ml-auto !min-h-8 !w-8" aria-label="Müziği kaldır" onClick={() => set({ music: null })}><Icon name="trash" size={15} /></button></div>
              <label className="block">Ses seviyesi<input type="range" className="w-full" min={0} max={1} step={0.05} value={doc.music.volume} onChange={(e) => set({ music: { ...doc.music!, volume: Number(e.target.value) } })} /></label>
              <div className="flex gap-2"><label>Fade-in (ms)<Num value={doc.music.fade_in_ms} min={0} step={100} w="" onChange={(v) => set({ music: { ...doc.music!, fade_in_ms: v } })} /></label><label>Fade-out (ms)<Num value={doc.music.fade_out_ms} min={0} step={100} w="" onChange={(v) => set({ music: { ...doc.music!, fade_out_ms: v } })} /></label></div>
              <label className="flex items-center gap-1"><input type="checkbox" checked={doc.music.ducking} onChange={(e) => set({ music: { ...doc.music!, ducking: e.target.checked } })} />Konuşma varken müziği kıs (ducking)</label>
            </div>
          ) : (
            <div className="flex max-h-24 flex-wrap gap-1 overflow-auto">
              {audioLib.data?.items.map((a) => <button key={a.id} className="btn-ghost" onClick={() => set({ music: { asset_id: a.id, volume: 0.3, fade_in_ms: 500, fade_out_ms: 1000, ducking: true } })}><Icon name="music" size={14} />{a.name.slice(0, 18)}</button>)}
              {audioLib.data?.items.length === 0 && <span className="text-muted">Kütüphanede ses yok (Çalışma Alanı'ndan ses yükleyin).</span>}
            </div>
          )}
        </section>

        <section className="space-y-3">
          <h3 className="text-base font-semibold">Katmanlar</h3>
          {doc.overlays.map((o, i) => (
            <div key={i} className="card space-y-1 p-2">
              <div className="flex items-center justify-between"><b>{o.kind === "text" ? "Metin" : "Logo"}</b><button className="btn-danger btn-icon !min-h-8 !w-8" aria-label="Katmanı sil" onClick={() => set({ overlays: doc.overlays.filter((_, k) => k !== i) })}><Icon name="trash" size={15} /></button></div>
              {o.kind === "text" && <input className="input" value={o.text} maxLength={300} onChange={(e) => set({ overlays: doc.overlays.map((x, k) => (k === i ? { ...o, text: e.target.value } : x)) })} />}
              <div className="flex items-center gap-1">
                <Num value={o.start_ms / 1000} min={0} step={0.5} onChange={(v) => set({ overlays: doc.overlays.map((x, k) => (k === i ? { ...o, start_ms: Math.round(v * 1000) } : x)) })} />–
                <Num value={o.end_ms / 1000} min={0.5} step={0.5} onChange={(v) => set({ overlays: doc.overlays.map((x, k) => (k === i ? { ...o, end_ms: Math.round(v * 1000) } : x)) })} /> sn
              </div>
              <select className="input" value={o.position} onChange={(e) => set({ overlays: doc.overlays.map((x, k) => (k === i ? { ...o, position: e.target.value } : x)) })}>{(o.kind === "text" ? ["top", "center", "bottom"] : ["tl", "tr", "bl", "br"]).map((v) => <option key={v}>{v}</option>)}</select>
            </div>
          ))}
          <div className="flex gap-1">
            <button className="btn-ghost" onClick={() => set({ overlays: [...doc.overlays, { kind: "text", text: "Metin", start_ms: 0, end_ms: Math.max(1000, total), position: "bottom", size_pct: 5, color: "FFFFFF" }] })}>Metin ekle</button>
            {imageLib.data?.items[0] && <button className="btn-ghost" title="Kütüphanedeki son görseli logo olarak ekler" onClick={() => set({ overlays: [...doc.overlays, { kind: "logo", asset_id: imageLib.data!.items[0].id, start_ms: 0, end_ms: Math.max(1000, total), position: "br", width_pct: 15 }] })}>Logo ekle</button>}
          </div>
          <p className="text-xs text-muted">Otomatik altyazı bu sürümde yok; metin katmanını elle ekleyin.</p>
        </section>

        <section className="space-y-3">
          <h3 className="text-base font-semibold">Kütüphaneden sahne ekle</h3>
          <div className="grid grid-cols-4 gap-2 sm:grid-cols-6 lg:grid-cols-3">
            {library.data?.items.map((a) => (
              <button key={a.id} title={`${a.name} · ${fmtDuration(a.duration_ms)}`} onClick={() => addScene(a)} className="space-y-0.5 text-left"><AssetThumb asset={a} size={64} /><div className="truncate text-xs text-muted">{fmtDuration(a.duration_ms)}</div></button>
            ))}
          </div>
          {library.data?.items.length === 0 && <p className="text-muted">Videonuz yok. Önce Çalışma Alanı'nda üretin ya da video yükleyin.</p>}
        </section>

        <BetweenFrames images={imageLib.data?.items ?? []} />
      </aside>
    </div>
  );
}

/** İki kare arası üret (SPEC 7): iki görsel → ImageToVideo{last_frame} modeli. */
function BetweenFrames({ images }: { images: Asset[] }) {
  const nav = useNavigate();
  const [first, setFirst] = useState("");
  const [last, setLast] = useState("");
  const [prompt, setPrompt] = useState("");
  const [msg, setMsg] = useState("");
  const go = useMutation({
    mutationFn: () => api<{ job_id: string; approval_reason: string | null }>("/api/actions/between-frames", { method: "POST", body: { first_asset_id: first, last_asset_id: last, prompt: prompt || undefined } }),
    onSuccess: () => nav("/"),
    onError: (e) => setMsg(e instanceof ApiError ? e.message : "Başarısız"),
  });
  return (
    <section className="space-y-2 border-t border-line pt-3">
      <h3 className="text-base font-semibold">İki kare arası üret</h3>
      <div className="grid grid-cols-2 gap-2">
        <select className="input" value={first} onChange={(e) => setFirst(e.target.value)}><option value="">Başlangıç karesi</option>{images.map((a) => <option key={a.id} value={a.id}>{a.name.slice(0, 20)}</option>)}</select>
        <select className="input" value={last} onChange={(e) => setLast(e.target.value)}><option value="">Bitiş karesi</option>{images.map((a) => <option key={a.id} value={a.id}>{a.name.slice(0, 20)}</option>)}</select>
      </div>
      <input className="input" placeholder="Prompt (isteğe bağlı)" value={prompt} onChange={(e) => setPrompt(e.target.value)} />
      <button className="btn-primary w-full" disabled={!first || !last || go.isPending} onClick={() => go.mutate()}>{go.isPending ? "Gönderiliyor…" : "Üret"}</button>
      {msg && <p className="text-xs text-danger">{msg}</p>}
    </section>
  );
}
