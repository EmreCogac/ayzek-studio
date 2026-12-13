// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, ApiError, usd } from "../api";
import { useAuth } from "../App";
import { fmtDate } from "../hooks";
import { ACTIVE, STATUS_TR, type Asset, type Job } from "../types";
import { Icon } from "./Icon";
import { AssetThumb } from "./MediaPicker";

/** Tally ışığı: çalışan iş kehribar ve nabız atar; biten iş yeşil; hata/iptal simge. */
export function StatusIcon({ status }: { status: string }) {
  const label = STATUS_TR[status] ?? status;
  if (ACTIVE.includes(status)) return <span className="tally tally-live" role="img" aria-label={label} title={label} />;
  if (status === "failed") return <span className="text-danger" role="img" aria-label="Başarısız" title="Başarısız"><Icon name="warning" size={14} /></span>;
  if (status === "cancelled") return <span className="text-muted" role="img" aria-label="İptal edildi" title="İptal edildi"><Icon name="cancel" size={14} /></span>;
  return <span className="tally tally-ok" role="img" aria-label="Tamamlandı" title="Tamamlandı" />;
}

export function Media({ a, controls = true, className = "" }: { a: Asset; controls?: boolean; className?: string }) {
  if (a.kind === "video") return <video key={a.id} src={a.url} poster={a.thumbnail_url ?? undefined} controls={controls} playsInline preload="metadata" className={className} />;
  if (a.kind === "audio") return <audio key={a.id} src={a.url} controls className="w-full" />;
  return <img key={a.id} src={a.url} alt={a.name} className={className} />;
}

function ratioOf(job: Job): string {
  const o = job.outputs[0];
  if (o?.width && o?.height) return `${o.width} / ${o.height}`;
  const ar = (job.input.raw?.aspect_ratio as string | undefined) ?? "";
  return /^\d+:\d+$/.test(ar) ? ar.replace(":", " / ") : "16 / 9";
}

function Placeholder({ job, children, compact }: { job: Job; children: React.ReactNode; compact: boolean }) {
  return (
    <div className="mx-auto flex w-full items-center justify-center rounded-xl border border-line bg-card" style={{ aspectRatio: ratioOf(job), maxWidth: compact ? 280 : 420, maxHeight: compact ? 220 : "60dvh" }}>
      {children}
    </div>
  );
}

export function JobResult({ job, compact = false }: { job: Job; compact?: boolean }) {
  const qc = useQueryClient();
  const { user } = useAuth();
  const isAdmin = user?.role === "owner" || user?.role === "admin";
  const act = useMutation({
    mutationFn: ({ path }: { path: string }) => api(`/api/jobs/${job.id}/${path}`, { method: "POST" }),
    onSettled: () => qc.invalidateQueries({ queryKey: ["jobs"] }),
  });
  const active = ACTIVE.includes(job.status);
  const text = job.result?.text as string | undefined;
  const o = job.outputs[0];
  const mediaClass = `mx-auto block w-auto max-w-full rounded-xl bg-black ${compact ? "max-h-56" : "max-h-[min(68dvh,720px)]"}`;
  return (
    <div className="space-y-3">
      {job.status === "completed" && job.outputs.length > 0 ? (
        <div className="space-y-2">{job.outputs.map((x) => <Media key={x.id} a={x} className={mediaClass} />)}</div>
      ) : job.status === "completed" && text ? (
        <pre className="max-h-72 w-full overflow-auto whitespace-pre-wrap rounded-xl border border-line bg-card p-4 text-sm">{text}</pre>
      ) : job.status === "failed" ? (
        <Placeholder job={job} compact={compact}>
          <div className="space-y-2 p-6 text-center">
            <div className="mx-auto w-fit text-danger"><Icon name="warning" size={28} /></div>
            <div className="text-sm font-semibold">Üretim başarısız oldu</div>
            <p className="break-words text-xs text-muted">{job.error_message ?? "Sağlayıcı hata ayrıntısı vermedi."}</p>
          </div>
        </Placeholder>
      ) : job.status === "awaiting_approval" ? (
        <Placeholder job={job} compact={compact}>
          <div className="space-y-3 p-6 text-center">
            <div className="text-sm font-semibold">Onay bekliyor</div>
            <p className="text-xs text-muted">{job.input.approval_reason ?? "Tahmini maliyet eşiği aşıyor."}</p>
            {isAdmin ? (
              <div className="flex justify-center gap-2">
                <button className="btn-primary" onClick={() => act.mutate({ path: "approve" })}>Onayla</button>
                <button className="btn-danger" onClick={() => act.mutate({ path: "reject" })}>Reddet</button>
              </div>
            ) : (
              <p className="text-xs text-muted">Bir yönetici onaylayınca üretim başlar.</p>
            )}
          </div>
        </Placeholder>
      ) : job.status === "cancelled" ? (
        <Placeholder job={job} compact={compact}><p className="p-6 text-center text-sm text-muted">İptal edildi{job.error_message ? `: ${job.error_message}` : ""}</p></Placeholder>
      ) : (
        <Placeholder job={job} compact={compact}>
          <div className="flex flex-col items-center gap-3 p-8" role="status" aria-live="polite">
            <span className="tally tally-live !h-3 !w-3" />
            <span className="text-sm font-semibold">{STATUS_TR[job.status] ?? job.status}…</span>
            <span className="max-w-[16rem] text-center text-xs text-muted">Üretim birkaç dakika sürebilir. Bu sayfayı kapatabilirsiniz; sonuç geçmişte görünür.</span>
          </div>
        </Placeholder>
      )}
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
        <span>{fmtDate(job.created_at)}</span>
        <span className="chip">{job.model_name}</span>
        <span className="chip" title="Gerçek veya tahmini maliyet">{job.cost_actual_usd_micro !== null ? usd(job.cost_actual_usd_micro) : `≈ ${usd(job.cost_estimate_usd_micro)}`}</span>
        {job.fallback_used && <span className="chip text-warn">yedek model</span>}
        <span className="ml-auto flex flex-wrap items-center gap-2">
          {active && job.status !== "awaiting_approval" && <button className="btn-ghost" onClick={() => act.mutate({ path: "cancel" })}>İptal et</button>}
          {(job.status === "failed" || job.status === "cancelled") && <button className="btn-ghost" onClick={() => act.mutate({ path: "retry" })}><Icon name="reuse" size={15} />Yeniden dene</button>}
          {o && <a className="btn-ghost" href={o.url} download target="_blank" rel="noreferrer"><Icon name="download" size={15} />İndir</a>}
        </span>
        {act.error instanceof ApiError && <span className="w-full text-danger" role="alert">{act.error.message}</span>}
      </div>
    </div>
  );
}

export function InputThumbs({ job }: { job: Job }) {
  if (job.inputs.length === 0) return null;
  return <div className="flex flex-wrap gap-1.5">{job.inputs.map((a) => <AssetThumb key={a.id} asset={a} size={44} />)}</div>;
}
