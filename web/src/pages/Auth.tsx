// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { Navigate, useNavigate, useSearchParams } from "react-router-dom";
import { api, ApiError, setToken } from "../api";
import { useAuth } from "../App";
import { Mark } from "../components/Brand";
import { ScreenMarks } from "../components/Viewfinder";
import type { User } from "../types";

function Shell({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="grid h-full overflow-y-auto lg:grid-cols-[1.15fr_1fr]">
      <aside className="hidden p-4 lg:block">
        <div className="screen h-full! w-full!">
          <ScreenMarks at={[[20, 22], [80, 22], [20, 58], [80, 58]]} />
          <div className="mt-auto space-y-4 p-12">
            <p className="wordmark text-6xl xl:text-7xl">ayzek<br />studio</p>
            <p className="max-w-sm text-base leading-relaxed">Video ve görsel üretin. Her üretimin maliyeti kayda geçer, dosyalar kendi deponuzda kalır.</p>
          </div>
        </div>
      </aside>
      <main className="flex items-center justify-center px-6 py-10">
        <div className="w-full max-w-sm space-y-6">
          <div className="flex items-center gap-2.5 lg:hidden">
            <Mark size={36} />
            <span className="wordmark text-xl">ayzek <span className="font-medium text-muted">studio</span></span>
          </div>
          <h1 className="page-title">{title}</h1>
          {children}
        </div>
      </main>
    </div>
  );
}

function Field({ label, ...p }: { label: string } & React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <label className="block space-y-1.5">
      <span className="label">{label}</span>
      <input className="input" {...p} />
    </label>
  );
}

async function session(path: string, body: unknown, setUser: (u: User) => void) {
  const r = await api<{ access_token: string; user: User }>(path, { method: "POST", body });
  setToken(r.access_token);
  setUser(r.user);
}

export function Login() {
  const { user, setUser } = useAuth();
  const nav = useNavigate();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const [setupRequired, setSetupRequired] = useState(false);
  useEffect(() => { api<{ setup_required: boolean }>("/api/auth/status").then((s) => setSetupRequired(s.setup_required)).catch(() => {}); }, []);
  if (user) return <Navigate to="/" replace />;
  if (setupRequired) return <Navigate to="/setup" replace />;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setErr("");
    try { await session("/api/auth/login", { email, password }, setUser); nav("/"); }
    catch (x) { setErr(x instanceof ApiError && x.status === 429 ? "Çok fazla deneme; biraz bekleyin." : "E-posta veya parola hatalı"); }
    finally { setBusy(false); }
  };
  return (
    <Shell title="Giriş yap">
      <form onSubmit={submit} className="space-y-4">
        <Field label="E-posta" type="email" autoComplete="username" placeholder="ad@alanadi.com" required value={email} onChange={(e) => setEmail(e.target.value)} />
        <Field label="Parola" type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />
        {err && <p className="text-sm text-danger" role="alert">{err}</p>}
        <button className="btn-primary btn-lg w-full" disabled={busy || !email || !password}>{busy ? "Giriş yapılıyor…" : "Giriş yap"}</button>
      </form>
    </Shell>
  );
}

export function Setup() {
  const { setUser } = useAuth();
  const nav = useNavigate();
  const [f, setF] = useState({ org_name: "", email: "", password: "" });
  const [err, setErr] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setErr("");
    try { await session("/api/auth/setup", f, setUser); nav("/"); }
    catch (x) { setErr(x instanceof ApiError ? x.message : "Kurulum başarısız"); }
  };
  return (
    <Shell title="İlk kurulum">
      <p className="text-sm text-muted">Bu hesap organizasyonun <b>sahibi (owner)</b> olur. Diğer kullanıcılar davetle eklenir; açık kayıt yoktur.</p>
      <form onSubmit={submit} className="space-y-4">
        <Field label="Organizasyon adı" value={f.org_name} onChange={(e) => setF({ ...f, org_name: e.target.value })} />
        <Field label="E-posta" type="email" autoComplete="email" placeholder="ad@alanadi.com" value={f.email} onChange={(e) => setF({ ...f, email: e.target.value })} />
        <Field label="Parola (en az 10 karakter)" type="password" autoComplete="new-password" value={f.password} onChange={(e) => setF({ ...f, password: e.target.value })} />
        {err && <p className="text-sm text-danger" role="alert">{err}</p>}
        <button className="btn-primary btn-lg w-full" disabled={!f.org_name || !f.email || f.password.length < 10}>Kurulumu tamamla</button>
      </form>
    </Shell>
  );
}

export function AcceptInvite() {
  const { setUser } = useAuth();
  const nav = useNavigate();
  const [sp] = useSearchParams();
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [err, setErr] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    try { await session("/api/auth/accept-invite", { token: sp.get("token"), password, display_name: name || undefined }, setUser); nav("/"); }
    catch (x) { setErr(x instanceof ApiError ? x.message : "Davet kabul edilemedi"); }
  };
  return (
    <Shell title="Daveti kabul et">
      <form onSubmit={submit} className="space-y-4">
        <Field label="Görünen ad" value={name} onChange={(e) => setName(e.target.value)} />
        <Field label="Parola (en az 10 karakter)" type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} />
        {err && <p className="text-sm text-danger" role="alert">{err}</p>}
        <button className="btn-primary btn-lg w-full" disabled={password.length < 10}>Hesabı oluştur</button>
      </form>
    </Shell>
  );
}
