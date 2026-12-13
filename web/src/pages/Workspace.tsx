// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Çalışma Alanı: legacy'nin tek ekranlı akışı (docs/legacy-ux.md U1–U12) — geçmiş + sonuç + komut alanı.
import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError, usd } from "../api";
import { Icon } from "../components/Icon";
import { Viewfinder } from "../components/Viewfinder";
import { InputThumbs, JobResult, StatusIcon } from "../components/JobView";
import { ModelPickerModal } from "../components/ModelPicker";
import { cleanValues, defaultsOf, missingRequired, SchemaForm, type Values } from "../schema-form/SchemaForm";
import { useDebounced } from "../hooks";
import { ACTIVE, type Job, type Model, type Schema } from "../types";

interface ModelDetail { model: Model; form_schema: Schema | null; schema_version: number | null }

export function Workspace() {
  const qc = useQueryClient();
  const [sp, setSp] = useSearchParams();
  const [model, setModel] = useState<Model | null>(null);
  const [values, setValues] = useState<Values>({});
  const [picker, setPicker] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  const [err, setErr] = useState("");
  const [drawer, setDrawer] = useState(false);
  const [tab, setTab] = useState<"compose" | "result">("compose");

  const jobs = useQuery({
    queryKey: ["jobs", "list"],
    queryFn: () => api<{ items: Job[] }>("/api/jobs?limit=100"),
    refetchInterval: (q) => (q.state.data?.items.some((j) => ACTIVE.includes(j.status)) ? 4000 : false), // SSE kopunca yedek (U10)
  });
  const detail = useQuery({ queryKey: ["model", model?.id], queryFn: () => api<ModelDetail>(`/api/models/${model!.id}`), enabled: !!model });
  const schema = detail.data?.form_schema ?? null;

  // ?model=<id> ile (katalogdan) gelindiyse yükle; yoksa varsayılan: image_to_video
  const wanted = sp.get("model");
  useEffect(() => {
    (async () => {
      if (model) return;
      if (wanted) {
        const d = await api<ModelDetail>(`/api/models/${wanted}`).catch(() => null);
        if (d) { setModel(d.model); return; }
      }
      const l = await api<{ items: Model[] }>("/api/models?capability=image_to_video&limit=1").catch(() => null);
      if (l?.items[0]) setModel(l.items[0]);
    })();
  }, [wanted, model]);
  // model değişince ayarlar şema varsayılanlarına döner (U4)
  useEffect(() => { if (schema) setValues(defaultsOf(schema)); }, [schema]);
  // "Son kareden devam et": kare, formdaki başlangıç görseli alanına konur
  const frame = sp.get("frame");
  const frameField = sp.get("field");
  useEffect(() => {
    if (schema && frame && frameField && schema.properties?.[frameField]) {
      setValues((v) => ({ ...v, [frameField]: frame }));
      setSp({}, { replace: true });
    }
  }, [schema, frame, frameField, setSp]);

  const clean = useMemo(() => cleanValues(schema, values), [schema, values]);
  const dClean = useDebounced(clean, 400);
  const est = useQuery({
    queryKey: ["estimate", model?.id, JSON.stringify(dClean)],
    queryFn: () => api<{ usd_micro: number | null; source: string }>(`/api/models/${model!.id}/estimate`, { method: "POST", body: { raw: dClean } }),
    enabled: !!model && !!schema,
  });
  const missing = missingRequired(schema, clean);

  const create = useMutation({
    mutationFn: () => api<{ job_id: string; status: string; warnings: string[]; approval_reason: string | null }>("/api/jobs", { method: "POST", body: { model_id: model!.id, raw: clean }, headers: { "Idempotency-Key": crypto.randomUUID() } }),
    onSuccess: (r) => {
      setErr("");
      setNotice(r.status === "awaiting_approval" ? `Onay bekliyor: ${r.approval_reason ?? ""}` : r.warnings.join(" "));
      setSelected(r.job_id);
      setValues((v) => ({ ...v, prompt: "" }));
      qc.invalidateQueries({ queryKey: ["jobs"] });
    },
    onError: (e) => setErr(e instanceof ApiError ? (Array.isArray(e.details) ? `${e.message}: ${(e.details as string[]).join("; ")}` : e.message) : "İstek başarısız"),
  });

  const reuse = async (job: Job) => {
    const fs = await api<{ model_id: string; raw: Values; dropped_fields: string[] }>(`/api/jobs/${job.id}/form-state`);
    const d = await api<ModelDetail>(`/api/models/${fs.model_id}`);
    setModel(d.model);
    setSp({}, { replace: true });
    setTimeout(() => setValues({ ...defaultsOf(d.form_schema), ...fs.raw }), 0);
    if (fs.dropped_fields.length) setNotice(`Şemada artık olmayan alanlar atıldı: ${fs.dropped_fields.join(", ")}`);
  };
  const del = useMutation({
    mutationFn: (id: string) => api(`/api/jobs/${id}`, { method: "DELETE" }),
    onSuccess: () => { setSelected(null); qc.invalidateQueries({ queryKey: ["jobs"] }); },
  });

  const list = jobs.data?.items ?? [];
  const current = list.find((j) => j.id === selected) ?? null;
  const recent = list.filter((j) => j.status === "completed" && j.outputs.length > 0).slice(0, 8);
  const str = (k: string) => (values[k] === undefined || values[k] === "" ? null : String(values[k]));
  const aspect = str("aspect_ratio");
  const prompt = str("prompt") ?? str("text") ?? str("script") ?? "";
  const specs = [aspect, str("resolution"), str("duration") && `${str("duration")} sn`, model?.display_name].filter((x): x is string => !!x);
  const estText = est.isFetching ? "…" : est.data?.usd_micro != null ? `${est.data.source === "static_list" ? "~" : "≈ "}${usd(est.data.usd_micro)}` : "—";
  const pick = (id: string) => { setSelected(id); setDrawer(false); setTab("result"); };
  const submit = () => { setTab("result"); create.mutate(); };

  const newJob = () => { setSelected(null); setNotice(""); setDrawer(false); setTab("compose"); };
  const history = (
    <>
      <div className="flex items-center justify-between gap-2 border-b border-line p-3">
        <h2 className="text-base font-bold">Geçmiş</h2>
        <div className="flex items-center gap-2">
          <button className="btn-primary" onClick={newJob}><Icon name="plus" size={16} />Yeni üretim</button>
          <button className="btn-ghost btn-icon lg:hidden" aria-label="Geçmişi kapat" onClick={() => setDrawer(false)}><Icon name="close" size={16} /></button>
        </div>
      </div>
      <div className="flex-1 space-y-0.5 overflow-y-auto p-2">
        {jobs.isLoading && <p className="p-3 text-sm text-muted" role="status">Yükleniyor…</p>}
        {!jobs.isLoading && list.length === 0 && <p className="p-3 text-sm leading-relaxed text-muted">Henüz üretim yok. İlk üretiminiz burada listelenecek.</p>}
        {list.map((j) => {
          const o = j.status === "completed" ? j.outputs[0] : undefined;
          const thumb = o && (o.thumbnail_url ?? (o.kind === "image" ? o.url : null));
          return (
            <div key={j.id} className={`group flex items-center gap-1 rounded-lg ${j.id === selected ? "bg-raised ring-1 ring-inset ring-primary" : "hover:bg-raised"}`}>
              <button className="flex min-w-0 flex-1 items-center gap-2.5 rounded-lg p-2 text-left" aria-current={j.id === selected} onClick={() => pick(j.id)}>
                <span className="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded bg-page">
                  {thumb ? <img src={thumb} alt="" loading="lazy" className="h-full w-full object-cover" /> : <StatusIcon status={j.status} />}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{j.title || "Başlıksız üretim"}</span>
                  <span className="block truncate text-xs text-muted">{new Date(j.created_at).toLocaleDateString("tr-TR")}, {j.model_name}</span>
                </span>
              </button>
              <button className="mr-1 rounded-md p-2 text-muted opacity-0 hover:text-danger focus-visible:opacity-100 group-hover:opacity-100 pointer-coarse:opacity-100" aria-label={`“${j.title || "Başlıksız üretim"}” üretimini sil`} onClick={() => { if (confirm("Bu üretim geçmişten silinsin mi?")) del.mutate(j.id); }}><Icon name="trash" size={15} /></button>
            </div>
          );
        })}
      </div>
    </>
  );

  const stage = !current ? (
    <div className="flex h-full min-h-0 flex-col gap-4 p-4 lg:p-6">
      <div className="min-h-[18rem] flex-1">
        <Viewfinder aspect={aspect} prompt={prompt} specs={specs} />
      </div>
      <button className="btn-primary btn-lg self-center lg:hidden" onClick={() => setTab("compose")}>{prompt ? "Ayarlara dön" : "Üretime başla"}</button>
      {recent.length > 0 && (
        <section aria-label="Son üretimler" className="shrink-0 space-y-2">
          <h2 className="text-sm font-semibold text-muted">Son üretimler</h2>
          <div className="no-scrollbar flex gap-2 overflow-x-auto">
            {recent.map((j) => (
              <button key={j.id} onClick={() => pick(j.id)} className="h-20 shrink-0 overflow-hidden rounded-lg border border-line bg-card hover:border-primary" aria-label={j.title || "Üretimi aç"} title={j.title}>
                {j.outputs[0].thumbnail_url || j.outputs[0].kind === "image" ? <img src={j.outputs[0].thumbnail_url ?? j.outputs[0].url} alt="" loading="lazy" className="h-full w-auto min-w-12 object-cover" /> : <span className="flex h-full w-20 items-center justify-center text-muted"><Icon name="play" size={22} /></span>}
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  ) : (
    <div className="mx-auto w-full max-w-3xl space-y-5 px-4 py-6 lg:px-8">
      <JobResult job={current} />
      <section className="space-y-3 rounded-xl border border-line bg-card p-4" aria-label="İstem">
        <InputThumbs job={current} />
        <p className="whitespace-pre-wrap break-words text-sm leading-relaxed">{current.title}</p>
        <div className="flex flex-wrap items-center gap-1.5">
          {["aspect_ratio", "resolution", "duration"].map((k) => current.input.raw?.[k] !== undefined && <span key={k} className="chip">{String(current.input.raw[k])}{k === "duration" ? " sn" : ""}</span>)}
          <button className="btn-ghost ml-auto" onClick={() => { reuse(current); setTab("compose"); }}><Icon name="reuse" size={15} />Ayarları yeniden kullan</button>
        </div>
      </section>
      {current.input.warnings?.map((w) => <p key={w} className="flex items-start gap-2 text-sm text-warn"><Icon name="warning" size={16} className="mt-0.5 shrink-0" />{w}</p>)}
    </div>
  );

  const compose = (
    <div className="flex h-full min-h-0 flex-col">
      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto p-4 lg:p-5">
        <div>
          <div className="label mb-1.5">Model</div>
          <button className="flex w-full items-center justify-between gap-3 rounded-xl border border-line bg-page p-3 text-left transition-colors hover:border-muted" onClick={() => setPicker(true)} aria-haspopup="dialog">
            <span className="min-w-0">
              <span className="block truncate font-semibold">{model ? model.display_name : "Model seçin"}</span>
              {model && <span className="block truncate text-xs text-muted">{model.category}{model.capabilities[0] ? `, ${model.capabilities[0]}` : ""}</span>}
            </span>
            <span className="flex shrink-0 items-center gap-1 text-sm font-semibold text-accent">Değiştir<Icon name="chevron" size={16} /></span>
          </button>
        </div>
        {detail.isLoading ? <p className="text-sm text-muted" role="status">Form yükleniyor…</p> : <SchemaForm schema={schema} value={values} onChange={setValues} />}
      </div>
      <div className="space-y-2 border-t border-line bg-card p-4 pb-[max(1rem,env(safe-area-inset-bottom))]">
        {missing.length > 0 && model && <p className="text-xs text-muted">Göndermek için doldurun: {missing.map((k) => String(schema?.properties?.[k]?.title ?? k)).join(", ")}</p>}
        {notice && <p className="text-xs text-warn" role="status">{notice}</p>}
        {err && <p className="text-xs text-danger" role="alert">{err}</p>}
        <div className="flex items-center gap-3">
          <div className="min-w-0" title="Sağlayıcının canlı fiyat tahmini">
            <div className="text-xs text-muted">Tahmini maliyet</div>
            <div className="text-lg font-semibold tabular-nums leading-tight">{estText}</div>
          </div>
          <button className="btn-primary btn-lg ml-auto min-w-36" disabled={!model || create.isPending || missing.length > 0} onClick={submit}>
            {create.isPending ? "Gönderiliyor…" : <>Üret<Icon name="send" size={16} /></>}
          </button>
        </div>
      </div>
    </div>
  );

  return (
    <div className="relative flex h-full min-h-0 flex-col lg:flex-row">
      {/* Mobil/tablet üst çubuğu: geçmiş + sekmeler */}
      <div className="flex shrink-0 items-center gap-2 border-b border-line p-2 lg:hidden">
        <button className="btn-ghost" onClick={() => setDrawer(true)} aria-label="Geçmişi aç"><Icon name="history" size={16} />Geçmiş</button>
        <div className="seg ml-auto" role="tablist" aria-label="Stüdyo bölümü">
          {([["compose", "Oluştur"], ["result", "Sonuç"]] as const).map(([k, l]) => (
            <button key={k} role="tab" aria-selected={tab === k} onClick={() => setTab(k)} className="pointer-coarse:min-h-10">{l}</button>
          ))}
        </div>
      </div>

      {drawer && <div className="fixed inset-0 top-14 z-30 bg-black/50 lg:hidden" onClick={() => setDrawer(false)} aria-hidden="true" />}
      <aside aria-label="Geçmiş" className={`${drawer ? "fixed bottom-0 left-0 top-14 z-40 flex w-[min(20rem,88vw)] shadow-2xl" : "hidden"} shrink-0 flex-col border-r border-line bg-card lg:static lg:flex lg:w-64 lg:shadow-none xl:w-72`}>
        {history}
      </aside>

      <section className={`${tab === "result" ? "flex" : "hidden"} min-h-0 min-w-0 flex-1 flex-col overflow-y-auto lg:flex`} aria-label="Sonuç">{stage}</section>
      <section className={`${tab === "compose" ? "flex" : "hidden"} min-h-0 flex-1 flex-col bg-card lg:flex lg:w-[22rem] lg:flex-none lg:border-l lg:border-line xl:w-[25rem]`} aria-label="Üretim ayarları">{compose}</section>
      {picker && <ModelPickerModal selected={model?.id} onClose={() => setPicker(false)} onPick={(m) => { setModel(m); setSp({}, { replace: true }); }} />}
    </div>
  );
}
