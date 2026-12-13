// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Yönetim: sağlayıcı anahtarları + senkron, kullanıcılar/davetler, organizasyon ayarları, model yönetimi, denetim.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ApiError, usd } from "../api";
import { useAuth } from "../App";
import { fmtDate, useDebounced } from "../hooks";
import type { Model } from "../types";

type Tab = "providers" | "users" | "settings" | "models" | "audit";
const TABS: [Tab, string][] = [["providers", "Sağlayıcılar"], ["users", "Kullanıcılar"], ["settings", "Ayarlar"], ["models", "Modeller"], ["audit", "Denetim"]];

export function Admin() {
  const [tab, setTab] = useState<Tab>("providers");
  return (
    <div className="h-full overflow-y-auto px-4 py-6 md:px-8">
      <h1 className="page-title mb-4">Yönetim</h1>
      <div className="seg no-scrollbar mb-5 max-w-full overflow-x-auto" role="tablist" aria-label="Yönetim bölümleri">{TABS.map(([k, l]) => <button key={k} role="tab" aria-selected={tab === k} onClick={() => setTab(k)}>{l}</button>)}</div>
      {tab === "providers" && <Providers />}
      {tab === "users" && <Users />}
      {tab === "settings" && <Settings />}
      {tab === "models" && <Models />}
      {tab === "audit" && <Audit />}
    </div>
  );
}

function useMsg() {
  const [m, setM] = useState<{ ok: boolean; t: string } | null>(null);
  const run = async (f: () => Promise<unknown>, ok = "Kaydedildi") => {
    try { await f(); setM({ ok: true, t: ok }); } catch (e) { setM({ ok: false, t: e instanceof ApiError ? e.message : "Hata" }); }
  };
  const el = m && <span className={`text-xs ${m.ok ? "text-ok" : "text-danger"}`}>{m.t}</span>;
  return { run, el };
}

interface Prov { id: string; models: number; enabled: boolean; mode: string; last_catalog_sync_at: string | null; balance_usd_micro: number | null; key: { source: string; last4: string | null }; capabilities: { webhook: boolean; cancel: string } }

function Providers() {
  const qc = useQueryClient();
  const q = useQuery({ queryKey: ["providers"], queryFn: () => api<Prov[]>("/api/admin/providers") });
  const [keys, setKeys] = useState<Record<string, string>>({});
  const { run, el } = useMsg();
  const refresh = () => qc.invalidateQueries({ queryKey: ["providers"] });
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted">Sağlayıcı anahtarları kurulumunuza aittir; ana anahtarla şifreli saklanır ve bir daha gösterilmez. Panelde girilen anahtar ortam değişkeninin önüne geçer.</p>
      {q.data?.map((p) => (
        <div key={p.id} className="card space-y-3 p-4">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="text-base font-semibold">{p.id}</h3>
            <span className="chip">{p.models} model</span>
            <span className="chip">anahtar: {p.key.source}{p.key.last4 ? ` …${p.key.last4}` : ""}</span>
            <span className="chip">bakiye: {usd(p.balance_usd_micro)}</span>
            <span className="chip">webhook: {p.capabilities.webhook ? "evet" : "hayır"} · iptal: {p.capabilities.cancel}</span>
            <span className="text-xs text-muted">son senkron: {p.last_catalog_sync_at ? fmtDate(p.last_catalog_sync_at) : "—"}</span>
            {el}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <input className="input sm:!w-80" type="password" autoComplete="off" placeholder="Yeni API anahtarı" value={keys[p.id] ?? ""} onChange={(e) => setKeys({ ...keys, [p.id]: e.target.value })} />
            <button className="btn-primary" disabled={!keys[p.id]} onClick={() => run(async () => { await api(`/api/admin/providers/${p.id}/key`, { method: "PUT", body: { api_key: keys[p.id] } }); setKeys({ ...keys, [p.id]: "" }); refresh(); })}>Kaydet</button>
            <button className="btn-ghost" onClick={() => run(async () => { await api(`/api/admin/providers/${p.id}/key`, { method: "DELETE" }); refresh(); }, "Anahtar silindi")}>Anahtarı sil</button>
            <button className="btn-ghost" onClick={() => run(async () => { const r = await api<{ balance_usd_micro: number | null }>(`/api/admin/providers/${p.id}/test`, { method: "POST" }); refresh(); alert(`Bağlantı tamam. Bakiye: ${usd(r.balance_usd_micro)}`); }, "Bağlantı tamam")}>Bağlantıyı test et</button>
            <button className="btn-ghost" onClick={() => run(async () => { await api("/api/admin/sync", { method: "POST", body: { provider: p.id } }); }, "Senkron kuyruğa alındı")}>Şimdi senkronize et</button>
            <button className="btn-ghost" onClick={() => run(async () => { await api("/api/admin/sync", { method: "POST", body: { provider: p.id, force: true } }); }, "Tam tarama kuyruğa alındı")}>Tam tarama</button>
          </div>
        </div>
      ))}
    </div>
  );
}

interface UserRow { id: string; email: string; display_name: string; role: string; status: string; last_login_at: string | null }
function Users() {
  const { user: me } = useAuth();
  const qc = useQueryClient();
  const q = useQuery({ queryKey: ["users"], queryFn: () => api<{ users: UserRow[]; invitations: { id: string; email: string; role: string; expires_at: string }[] }>("/api/users") });
  const [email, setEmail] = useState("");
  const [role, setRole] = useState("member");
  const [link, setLink] = useState("");
  const { run, el } = useMsg();
  const refresh = () => qc.invalidateQueries({ queryKey: ["users"] });
  return (
    <div className="space-y-4">
      <div className="card space-y-2 p-4">
        <h3 className="text-base font-semibold">Davet et</h3>
        <p className="text-xs text-muted">Açık kayıt yoktur. Davet bağlantısı yalnızca bir kez gösterilir; 7 gün geçerlidir.</p>
        <div className="flex flex-wrap gap-2">
          <input className="input sm:!w-64" type="email" placeholder="e-posta" value={email} onChange={(e) => setEmail(e.target.value)} />
          <select className="input sm:!w-28" value={role} onChange={(e) => setRole(e.target.value)}><option value="member">member</option>{me?.role === "owner" && <option value="admin">admin</option>}</select>
          <button className="btn-primary" disabled={!email} onClick={() => run(async () => { const r = await api<{ accept_path: string }>("/api/users/invite", { method: "POST", body: { email, role } }); setLink(`${location.origin}${r.accept_path}`); setEmail(""); refresh(); }, "Davet oluşturuldu")}>Davet oluştur</button>
          {el}
        </div>
        {link && <input className="input font-mono" readOnly value={link} onFocus={(e) => e.currentTarget.select()} />}
      </div>
      <div className="card p-4">
        <div className="overflow-x-auto"><table className="w-full min-w-[34rem] text-sm">
          <thead><tr className="text-left text-muted"><th className="py-2 font-semibold">Kullanıcı</th><th>Rol</th><th>Durum</th><th>Son giriş</th><th /></tr></thead>
          <tbody>
            {q.data?.users.map((u) => (
              <tr key={u.id} className="border-t border-line">
                <td className="py-1.5">{u.display_name} <span className="text-muted">{u.email}</span></td>
                <td>{u.role}</td><td>{u.status}</td><td>{u.last_login_at ? fmtDate(u.last_login_at) : "—"}</td>
                <td className="text-right">{u.role !== "owner" && u.id !== me?.id && <button className="btn-ghost !py-0.5" onClick={() => run(async () => { await api(`/api/users/${u.id}`, { method: "PATCH", body: { status: u.status === "active" ? "disabled" : "active" } }); refresh(); }, "Güncellendi")}>{u.status === "active" ? "Devre dışı" : "Etkinleştir"}</button>}</td>
              </tr>
            ))}
          </tbody>
        </table></div>
        {q.data?.invitations.map((i) => <div key={i.id} className="mt-2 flex items-center justify-between border-t border-line pt-2 text-sm"><span>Bekleyen davet: {i.email} ({i.role})</span><button className="btn-danger !py-0.5" onClick={() => run(async () => { await api(`/api/users/invitations/${i.id}`, { method: "DELETE" }); refresh(); }, "Davet iptal")}>İptal</button></div>)}
      </div>
    </div>
  );
}

interface OrgSettings { approval_threshold_usd_micro: number | null; delete_provider_media: boolean; moderation: { mode: string; fail: string }; consent: { version: string; aydinlatma_metni: string; acik_riza_metni: string }; low_balance_usd_micro: number | null }
function Settings() {
  const q = useQuery({ queryKey: ["settings"], queryFn: () => api<OrgSettings>("/api/settings") });
  const [s, setS] = useState<OrgSettings | null>(null);
  const { run, el } = useMsg();
  const cur = s ?? q.data;
  if (!cur) return null;
  const set = (p: Partial<OrgSettings>) => setS({ ...cur, ...p });
  const usdIn = (v: number | null) => (v === null ? "" : String(v / 1_000_000));
  const parse = (v: string) => (v === "" ? null : Math.round(Number(v) * 1_000_000));
  return (
    <div className="card max-w-3xl space-y-4 p-4">
      <h3 className="text-base font-semibold">Organizasyon ayarları</h3>
      <label className="block text-sm">Onay eşiği (USD) — tahmin bu tutara eşit/üstündeyse iş yönetici onayı bekler. Boş = kapalı.
        <input className="input mt-1 !w-40" type="number" min="0" step="0.01" value={usdIn(cur.approval_threshold_usd_micro)} onChange={(e) => set({ approval_threshold_usd_micro: parse(e.target.value) })} /></label>
      <label className="block text-sm">Sağlayıcı bakiyesi uyarı eşiği (USD)
        <input className="input mt-1 !w-40" type="number" min="0" step="1" value={usdIn(cur.low_balance_usd_micro)} onChange={(e) => set({ low_balance_usd_micro: parse(e.target.value) })} /></label>
      <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={cur.delete_provider_media} onChange={(e) => set({ delete_provider_media: e.target.checked })} /> Aynalamadan sonra sağlayıcıdaki medyayı sil</label>
      <div className="flex flex-wrap gap-3 text-sm">
        <label>Moderasyon<select className="input mt-1" value={cur.moderation.mode} onChange={(e) => set({ moderation: { ...cur.moderation, mode: e.target.value } })}><option>off</option><option>flag</option><option>block</option></select></label>
        <label>Sağlayıcı erişilemezse<select className="input mt-1" value={cur.moderation.fail} onChange={(e) => set({ moderation: { ...cur.moderation, fail: e.target.value } })}><option>open</option><option>closed</option></select></label>
      </div>
      <div className="space-y-2 border-t border-line pt-3">
        <h4 className="text-sm font-semibold">Rıza / aydınlatma metinleri (yer tutucu — hukuki gözden geçirme gerekir)</h4>
        <input className="input sm:!w-48" value={cur.consent.version} onChange={(e) => set({ consent: { ...cur.consent, version: e.target.value } })} placeholder="sürüm" />
        <textarea className="input" rows={3} value={cur.consent.aydinlatma_metni} onChange={(e) => set({ consent: { ...cur.consent, aydinlatma_metni: e.target.value } })} />
        <textarea className="input" rows={3} value={cur.consent.acik_riza_metni} onChange={(e) => set({ consent: { ...cur.consent, acik_riza_metni: e.target.value } })} />
      </div>
      <div className="flex items-center gap-2"><button className="btn-primary" onClick={() => run(async () => { await api("/api/settings", { method: "PUT", body: cur }); setS(null); q.refetch(); })}>Kaydet</button>{el}</div>
    </div>
  );
}

function Models() {
  const [qs, setQs] = useState("");
  const dq = useDebounced(qs, 250);
  const qc = useQueryClient();
  const q = useQuery({ queryKey: ["admin-models", dq], queryFn: () => api<{ items: Model[]; total: number }>(`/api/models?limit=60&include_hidden=true&include_coming_soon=true&q=${encodeURIComponent(dq)}`) });
  const patch = useMutation({ mutationFn: ({ id, body }: { id: string; body: Record<string, unknown> }) => api(`/api/admin/models/${id}`, { method: "PATCH", body }), onSuccess: () => qc.invalidateQueries({ queryKey: ["admin-models"] }) });
  return (
    <div className="space-y-3">
      <input className="input sm:!w-72" placeholder="Model ara…" value={qs} onChange={(e) => setQs(e.target.value)} />
      <span className="ml-2 text-xs text-muted">{q.data?.total} model</span>
      <div className="card divide-y divide-line">
        {q.data?.items.map((m) => (
          <div key={m.id} className="flex flex-wrap items-center gap-2 px-3 py-2 text-sm">
            <span className={`min-w-0 flex-1 truncate font-semibold sm:w-64 sm:flex-none ${m.hidden ? "line-through opacity-60" : ""}`}>{m.display_name}</span>
            <span className="chip">{m.category}</span><span className="chip">{m.quality_tier}</span>
            <span className="ml-auto flex gap-1">
              <button className="btn-ghost !py-0.5" onClick={() => patch.mutate({ id: m.id, body: { hidden: !m.hidden } })}>{m.hidden ? "Göster" : "Gizle"}</button>
              <button className="btn-ghost !py-0.5" onClick={() => { const n = prompt("Görünen ad (boş = sıfırla)", m.display_name); if (n !== null) patch.mutate({ id: m.id, body: { display_name_override: n === m.name ? "" : n } }); }}>Ad</button>
              {m.capabilities.slice(0, 1).map((c) => <button key={c} className="btn-ghost !py-0.5" title="Bu yetenek için varsayılan model yap" onClick={() => patch.mutate({ id: m.id, body: { default_for_capabilities: [c] } })}>Varsayılan yap</button>)}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

function Audit() {
  const q = useQuery({ queryKey: ["audit"], queryFn: () => api<{ id: number; action: string; target_type: string | null; target_id: string | null; at: string }[]>("/api/admin/audit?limit=200") });
  const qs = useQuery({ queryKey: ["queue"], queryFn: () => api<{ tasks: { kind: string; state: string; count: number }[]; jobs: { status: string; count: number }[] }>("/api/admin/queue"), refetchInterval: 5000 });
  return (
    <div className="space-y-4">
      <div className="card flex flex-wrap items-center gap-2 p-3 text-sm">
        <b>Kuyruk:</b>{qs.data?.tasks.map((t) => <span key={t.kind + t.state} className="chip">{t.kind}/{t.state}: {t.count}</span>)}
        <b className="ml-3">Job'lar:</b>{qs.data?.jobs.map((j) => <span key={j.status} className="chip">{j.status}: {j.count}</span>)}
      </div>
      <div className="card divide-y divide-line text-sm">{q.data?.map((a) => <div key={a.id} className="flex flex-col gap-0.5 px-3 py-2 sm:flex-row sm:gap-3"><span className="text-muted sm:w-40 sm:shrink-0">{fmtDate(a.at)}</span><span className="font-semibold sm:w-44 sm:shrink-0">{a.action}</span><span className="text-muted">{a.target_type} {a.target_id}</span></div>)}</div>
    </div>
  );
}
