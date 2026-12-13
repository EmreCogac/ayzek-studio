# ADR-0011: Frontend — React + TypeScript + Vite, OpenAPI'den tip güvenli client

- Durum: Önerildi · Tarih: 2026-12-02

## Bağlam
SPEC 2.1: React+TS SPA (Vite), client'ı `utoipa` OpenAPI'sinden üret, backend statik dosyaları servis edebilsin; Leptos ayrı karar olarak değerlendirilsin, varsayılan React.
Legacy UI Next.js + Tailwind v4 + framer-motion + react-hot-toast + react-icons idi; Türkçe, koyu/açık tema.

## Karar
- **React 19 + TypeScript (strict) + Vite.** Router: React Router (veri API'leri). Sunucu durumu: **TanStack Query**. Yerel durum: bileşen + küçük `zustand` (form/seçim). Stil: **Tailwind v4** (legacy tasarım dilini ve renk token'larını korumak için `globals.css` değişkenleri taşınır).
- **API client:** `utoipa` → `openapi.json` (CI artifact) → `openapi-typescript` + `openapi-fetch`. Üretilen dosya commit'lenmez; `npm run gen:api` ve CI'da "OpenAPI değişti ama client yenilenmedi" kontrolü.
- **Gerçek zamanlı:** `useJobStream()` kancası → SSE (ADR-0013); bağlantı koparsa TanStack Query yoklamasına düşer (legacy'nin 4 sn yenilemesi davranışı yedek olarak korunur).
- **Servis:** üretim build'i `web/dist` → `app` imajına gömülür (`tower-http::ServeDir` + SPA fallback `index.html`); geliştirmede Vite dev server + proxy.
- **i18n:** `react-i18next`, **varsayılan `tr`**, anahtarlar baştan (SPEC "etiketleri Türkçeleştir"); `en` sonra.
- **Test:** Vitest + Testing Library (şema-form birim testleri tablo-güdümlü), Playwright duman testleri (login → model seç → form → fiyat → job akışı, mock provider ile).
- **Erişilebilirlik:** klavye ile model seçici, odak halkaları, `prefers-reduced-motion`; legacy'deki tıklanabilir `div` kalıplarından kaçınılır.
- **Leptos değerlendirmesi:** tek dil kazancı var ama (1) medya widget'ları (MediaRecorder, kamera, sürükle-bırak, timeline) ekosistem olgunluğu düşük, (2) tasarım iterasyonu hızı, (3) ekip React biliyor (legacy). **Reddedildi**; ADR geri alınabilir çünkü API sözleşmesi OpenAPI.

## Alternatifler
- Next.js'i korumak (legacy): SPEC "Rust backend + SPA" diyor; Node runtime üretimde ikinci proses olur. Reddedildi.
- RTK Query / SWR: TanStack Query SSE ile `setQueryData` entegrasyonu için daha rahat.

## Sonuçlar
+ Backend tek binary + statik dosya; Node yalnızca build sırasında.
− Çok-sayfa SEO yok (panel için gerekmiyor).

## Doğrulanacaklar
- Timeline editörü (Faz 2) için kütüphane kararı: elle `<canvas>/DOM` mi yoksa hazır bileşen mi → Faz 2 başında küçük spike.
