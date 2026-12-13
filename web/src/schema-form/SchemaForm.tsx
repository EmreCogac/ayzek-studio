// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Şema güdümlü form (ADR-0010): alan türü → bileşen. Yeni model/sağlayıcı kod değişmeden forma düşer.
import { useState } from "react";
import { Icon } from "../components/Icon";
import { MediaPicker } from "../components/MediaPicker";
import type { Schema } from "../types";

export type Values = Record<string, unknown>;

export const MEDIA_HINTS: Record<string, "image" | "video" | "audio"> = { image: "image", images: "image", video: "video", videos: "video", audio: "audio", audios: "audio" };

export function orderedFields(schema: Schema | null): [string, Schema][] {
  if (!schema?.properties) return [];
  const props = schema.properties as Record<string, Schema>;
  const order: string[] = (schema["x-order"] as string[] | undefined) ?? Object.keys(props);
  return [...order.filter((k) => k in props), ...Object.keys(props).filter((k) => !order.includes(k))].map((k) => [k, props[k]] as [string, Schema]).filter(([, d]) => !d["x-hidden"]);
}

export function defaultsOf(schema: Schema | null): Values {
  const v: Values = {};
  for (const [k, d] of orderedFields(schema)) if (d.default !== undefined) v[k] = d.default;
  return v;
}

/** Boş/tanımsız değerleri atar; sayı alanlarını sayıya çevirir. */
export function cleanValues(schema: Schema | null, v: Values): Values {
  const out: Values = {};
  for (const [k, d] of orderedFields(schema)) {
    const x = v[k];
    if (x === undefined || x === "" || (Array.isArray(x) && x.length === 0)) continue;
    out[k] = (d.type === "integer" || d.type === "number") && typeof x === "string" ? Number(x) : x;
  }
  return out;
}

export function missingRequired(schema: Schema | null, v: Values): string[] {
  const req: string[] = schema?.required ?? [];
  return req.filter((k) => { const x = v[k]; return x === undefined || x === "" || (Array.isArray(x) && x.length === 0); });
}

/** "9:16" gibi bir seçenek için oranı gösteren küçük çerçeve. */
function RatioGlyph({ value }: { value: string }) {
  const m = value.match(/^(\d+):(\d+)$/);
  if (!m) return null;
  const w = Number(m[1]), h = Number(m[2]);
  const k = 14 / Math.max(w, h);
  return <span aria-hidden="true" className="inline-block shrink-0 rounded-[2px] border-[1.5px] border-current" style={{ width: w * k, height: h * k }} />;
}

function label(k: string, d: Schema) {
  return (d.title as string | undefined) ?? k;
}

function Field({ name, def, value, onChange, required }: { name: string; def: Schema; value: unknown; onChange: (v: unknown) => void; required: boolean }) {
  const hint = def["x-field"] as string | undefined;
  const media = hint ? MEDIA_HINTS[hint] : undefined;
  const id = `f-${name}`;
  const desc = def.description as string | undefined;
  const title = (
    <label htmlFor={id} className="label mb-1.5 flex items-center gap-1">
      {label(name, def)}
      {required && <span className="text-danger" aria-hidden="true">*</span>}
      {required && <span className="sr-only">(zorunlu)</span>}
    </label>
  );
  const help = desc ? <p className="hint mt-1 line-clamp-2" title={desc}>{desc}</p> : null;
  if (media) {
    return (
      <div role="group" aria-label={label(name, def)}>
        <div className="label mb-1.5 flex items-center gap-1">{label(name, def)}{required && <span className="text-danger" aria-hidden="true">*</span>}</div>
        <MediaPicker kind={media} multiple={def.type === "array"} max={def.maxItems as number | undefined} value={value as string | string[] | undefined} onChange={onChange} />
        {help}
      </div>
    );
  }
  if (Array.isArray(def.enum)) {
    const opts = def.enum as unknown[];
    return (
      <div>
        {opts.length <= 5 ? (
          <div role="radiogroup" aria-label={label(name, def)}>
            <div className="label mb-1.5">{label(name, def)}</div>
            <div className="flex flex-wrap gap-1.5">
              {opts.map((o) => (
                <button type="button" role="radio" aria-checked={value === o} key={String(o)} onClick={() => onChange(o)} className={`inline-flex min-h-9 items-center gap-2 rounded-lg border px-3 py-1.5 text-sm font-semibold transition-colors pointer-coarse:min-h-11 ${value === o ? "border-primary bg-primary/15 text-ink" : "border-line text-muted hover:bg-raised hover:text-ink"}`}><RatioGlyph value={String(o)} />{String(o)}</button>
              ))}
            </div>
          </div>
        ) : (
          <>
            {title}
            <select id={id} className="input" value={String(value ?? "")} onChange={(e) => onChange(opts.find((o) => String(o) === e.target.value))}>
              <option value="">Seçin…</option>
              {opts.map((o) => <option key={String(o)} value={String(o)}>{String(o)}</option>)}
            </select>
          </>
        )}
        {help}
      </div>
    );
  }
  if (def.type === "boolean") {
    return (
      <label className="flex min-h-9 cursor-pointer items-center gap-2.5 text-sm font-semibold">
        <input type="checkbox" checked={Boolean(value)} onChange={(e) => onChange(e.target.checked)} />
        {label(name, def)}
      </label>
    );
  }
  if (def.type === "integer" || def.type === "number") {
    const min = def.minimum as number | undefined;
    const max = def.maximum as number | undefined;
    const step = (def["x-step"] as number | undefined) ?? (def.type === "integer" ? 1 : 0.1);
    return (
      <div>
        {title}
        <div className="flex items-center gap-3">
          {min !== undefined && max !== undefined && <input type="range" aria-label={label(name, def)} className="min-w-0 flex-1" min={min} max={max} step={step} value={Number(value ?? min)} onChange={(e) => onChange(Number(e.target.value))} />}
          <input id={id} type="number" className="input !w-24" min={min} max={max} step={step} value={value === undefined ? "" : String(value)} onChange={(e) => onChange(e.target.value === "" ? undefined : Number(e.target.value))} />
        </div>
        {help}
      </div>
    );
  }
  if (def.type === "array" || def.type === "object") {
    return (
      <div>
        {title}
        <textarea id={id} className="input font-mono text-xs" rows={2} placeholder="JSON biçiminde girin" value={typeof value === "string" ? value : value === undefined ? "" : JSON.stringify(value)} onChange={(e) => { try { onChange(JSON.parse(e.target.value)); } catch { onChange(e.target.value); } }} />
        {help}
      </div>
    );
  }
  const long = name === "prompt" || name === "text" || name === "script" || (def.maxLength as number | undefined ?? 0) > 200;
  const ph = Array.isArray(def.examples) && def.examples.length ? String(def.examples[0]) : undefined;
  return (
    <div>
      {title}
      {long ? (
        <textarea id={id} className="input" rows={name === "prompt" ? 5 : 3} placeholder={ph} value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} />
      ) : (
        <input id={id} className="input" placeholder={ph} value={String(value ?? "")} onChange={(e) => onChange(e.target.value)} />
      )}
      {help}
    </div>
  );
}

/** İlk ~6 alan görünür; `x-group=advanced` ve fazlası "Gelişmiş" altında. */
export function SchemaForm({ schema, value, onChange }: { schema: Schema | null; value: Values; onChange: (v: Values) => void }) {
  const [adv, setAdv] = useState(false);
  const fields = orderedFields(schema);
  if (!schema) return <p className="rounded-lg border border-line bg-page p-3 text-sm text-muted">Bu modelin form şeması henüz senkronize edilmedi. Yönetim → Sağlayıcılar bölümünden “Şimdi senkronize et” ile katalogu yenileyin.</p>;
  const required = new Set<string>(schema.required ?? []);
  const primary: [string, Schema][] = [];
  const advanced: [string, Schema][] = [];
  fields.forEach(([k, d], i) => ((d["x-group"] === "advanced" || (i >= 7 && !required.has(k))) ? advanced : primary).push([k, d]));
  const render = ([k, d]: [string, Schema]) => (
    <Field key={k} name={k} def={d} required={required.has(k)} value={value[k]} onChange={(v) => onChange({ ...value, [k]: v })} />
  );
  return (
    <div className="space-y-4">
      {primary.map(render)}
      {advanced.length > 0 && (
        <div>
          <button type="button" className="flex min-h-9 items-center gap-1.5 text-sm font-semibold text-accent" aria-expanded={adv} onClick={() => setAdv(!adv)}><Icon name="chevron" size={16} className={adv ? "" : "-rotate-90"} />Gelişmiş ayarlar ({advanced.length})</button>
          {adv && <div className="mt-3 space-y-4">{advanced.map(render)}</div>}
        </div>
      )}
    </div>
  );
}
