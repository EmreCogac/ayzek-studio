// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { Link, NavLink, Navigate, Outlet, Route, Routes, useLocation, useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, onAuthChange, refreshSession, setToken, usd } from "./api";
import type { User } from "./types";
import { Login, Setup, AcceptInvite } from "./pages/Auth";
import { Workspace } from "./pages/Workspace";
import { Catalog } from "./pages/Catalog";
import { Gallery } from "./pages/Gallery";
import { Costs } from "./pages/Costs";
import { Admin } from "./pages/Admin";
import { Editor } from "./pages/Editor";
import { useJobStream } from "./hooks";
import { Icon, type IconName } from "./components/Icon";
import { Mark } from "./components/Brand";

interface AuthCtx { user: User | null; loading: boolean; setUser: (u: User | null) => void; logout: () => Promise<void> }
const Ctx = createContext<AuthCtx>({ user: null, loading: true, setUser: () => {}, logout: async () => {} });
export const useAuth = () => useContext(Ctx);

function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<User | null>(null);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    (async () => {
      if (await refreshSession()) {
        try {
          const me = await api<{ user: User }>("/api/me");
          setUser(me.user);
        } catch { /* oturum yok */ }
      }
      setLoading(false);
    })();
  }, []);
  const logout = useCallback(async () => {
    await fetch("/api/auth/logout", { method: "POST", credentials: "same-origin" });
    setToken(null);
    setUser(null);
  }, []);
  return <Ctx.Provider value={{ user, loading, setUser, logout }}>{children}</Ctx.Provider>;
}

function Protected() {
  const { user, loading } = useAuth();
  if (loading) return <div className="flex h-full items-center justify-center text-sm text-muted" role="status">Yükleniyor…</div>;
  if (!user) return <Navigate to="/login" replace />;
  return <Layout />;
}

function ThemeToggle() {
  const [t, setT] = useState(document.documentElement.getAttribute("data-theme") ?? "dark");
  const next = t === "dark" ? "light" : "dark";
  return (
    <button className="btn-ghost btn-icon" aria-label={`${next === "light" ? "Açık" : "Koyu"} temaya geç`} title="Tema" onClick={() => { setT(next); document.documentElement.setAttribute("data-theme", next); try { localStorage.setItem("theme", next); } catch { /* yok say */ } }}>
      <Icon name={t === "dark" ? "sun" : "moon"} size={16} />
    </button>
  );
}

interface NavItem { to: string; label: string; icon: IconName; end?: boolean; badge?: number }

function Badge({ n }: { n: number }) {
  return <span className="min-w-4 rounded-full bg-primary px-1 text-center text-xs font-bold leading-4 text-on-primary" title={`${n} iş onay bekliyor`}>{n}</span>;
}

function Layout() {
  const { user, logout } = useAuth();
  const nav = useNavigate();
  const loc = useLocation();
  const [menu, setMenu] = useState(false);
  useJobStream();
  const overview = useQuery({ queryKey: ["costs-overview"], queryFn: () => api<{ month_usd_micro: number; awaiting_approval: number }>("/api/costs/overview"), refetchInterval: 30_000 });
  useEffect(() => setMenu(false), [loc.pathname]);
  useEffect(() => {
    if (!menu) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setMenu(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [menu]);
  const isAdmin = user?.role === "owner" || user?.role === "admin";
  const waiting = overview.data?.awaiting_approval ?? 0;
  const month = usd(overview.data?.month_usd_micro);
  const items: NavItem[] = [
    { to: "/", label: "Stüdyo", icon: "studio", end: true },
    { to: "/catalog", label: "Modeller", icon: "grid" },
    { to: "/gallery", label: "Galeri", icon: "image" },
    { to: "/editor", label: "Editör", icon: "film" },
    { to: "/costs", label: "Maliyet", icon: "receipt", badge: waiting },
    ...(isAdmin ? [{ to: "/admin", label: "Yönetim", icon: "sliders" } as NavItem] : []),
  ];
  const rail = ({ isActive }: { isActive: boolean }) => `relative flex w-full flex-col items-center gap-1 rounded-lg py-2.5 text-xs font-semibold transition-colors ${isActive ? "bg-raised text-ink [&>svg]:text-accent" : "text-muted hover:bg-raised hover:text-ink"}`;
  const mob = ({ isActive }: { isActive: boolean }) => `flex items-center gap-3 rounded-lg px-3 py-3 text-base font-semibold ${isActive ? "bg-raised text-ink [&>svg]:text-accent" : "text-muted hover:bg-raised hover:text-ink"}`;
  const doLogout = async () => { await logout(); nav("/login"); };
  return (
    <div className="flex h-full flex-col lg:flex-row">
      {/* lg+: sol ray. Üst çubuk yok; yükseklik sahneye (dikey videoya) kalır. */}
      <div className="no-scrollbar hidden w-[5.25rem] shrink-0 flex-col items-center gap-5 overflow-y-auto border-r border-line bg-card px-2 py-4 lg:flex">
        <Link to="/" className="flex flex-col items-center gap-2" aria-label="ayzek studio, ana sayfa">
          <Mark size={36} />
          <span className="wordmark text-center text-xs">ayzek<br /><span className="font-medium text-muted">studio</span></span>
        </Link>
        <nav className="flex w-full flex-col gap-1" aria-label="Ana menü">
          {items.map((i) => (
            <NavLink key={i.to} to={i.to} end={i.end} className={rail}>
              <Icon name={i.icon} size={20} />
              {i.label}
              {!!i.badge && <span className="absolute right-2 top-1"><Badge n={i.badge} /></span>}
            </NavLink>
          ))}
        </nav>
        <div className="mt-auto flex flex-col items-center gap-2">
          <div className="text-center" title="Bu ay gerçek harcama (USD)">
            <div className="text-xs text-muted">Bu ay</div>
            <div className="text-xs font-bold tabular-nums">{month}</div>
          </div>
          <ThemeToggle />
          <button className="btn-ghost btn-icon" onClick={doLogout} aria-label={`Çıkış (${user?.display_name ?? ""})`} title={`Çıkış: ${user?.display_name ?? ""}`}><Icon name="logout" size={16} /></button>
        </div>
      </div>

      <header className="relative z-40 flex h-14 shrink-0 items-center justify-between gap-3 border-b border-line bg-card px-4 lg:hidden">
        <Link to="/" className="flex items-center gap-2.5">
          <Mark />
          <span className="wordmark text-base">ayzek <span className="font-medium text-muted">studio</span></span>
        </Link>
        <button className="btn-ghost btn-icon" aria-label={menu ? "Menüyü kapat" : "Menüyü aç"} aria-expanded={menu} onClick={() => setMenu(!menu)}>
          <Icon name={menu ? "close" : "menu"} />
        </button>
      </header>
      {menu && (
        <div className="fixed inset-x-0 bottom-0 top-14 z-30 lg:hidden" role="dialog" aria-label="Menü">
          <div className="absolute inset-0 bg-black/50" onClick={() => setMenu(false)} />
          <div className="relative max-h-full space-y-4 overflow-y-auto border-b border-line bg-card p-3 shadow-2xl">
            <nav className="space-y-1" aria-label="Ana menü">
              {items.map((i) => (
                <NavLink key={i.to} to={i.to} end={i.end} className={mob}>
                  <Icon name={i.icon} />
                  {i.label}
                  {!!i.badge && <Badge n={i.badge} />}
                </NavLink>
              ))}
            </nav>
            <div className="flex flex-wrap items-center gap-2 border-t border-line px-1 pt-3">
              <span className="chip">Bu ay {month}</span>
              <span className="min-w-0 flex-1 truncate text-sm text-muted">{user?.display_name}</span>
              <ThemeToggle />
              <button className="btn-ghost" onClick={doLogout}>Çıkış</button>
            </div>
          </div>
        </div>
      )}
      <main className="min-h-0 min-w-0 flex-1 overflow-hidden"><Outlet /></main>
    </div>
  );
}

export function App() {
  const qc = useQueryClient();
  useEffect(() => onAuthChange(() => qc.invalidateQueries()), [qc]);
  return (
    <AuthProvider>
      <Routes>
        <Route path="/login" element={<Login />} />
        <Route path="/setup" element={<Setup />} />
        <Route path="/accept-invite" element={<AcceptInvite />} />
        <Route element={<Protected />}>
          <Route path="/" element={<Workspace />} />
          <Route path="/catalog" element={<Catalog />} />
          <Route path="/gallery" element={<Gallery />} />
          <Route path="/editor/*" element={<Editor />} />
          <Route path="/costs" element={<Costs />} />
          <Route path="/admin" element={<Admin />} />
        </Route>
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </AuthProvider>
  );
}
