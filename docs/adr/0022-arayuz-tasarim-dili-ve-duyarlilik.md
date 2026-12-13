# ADR-0022: Arayüz tasarım dili ve duyarlı düzen

- Durum: Kabul edildi · Tarih: 2026-12-02 · Güncelleme: 2026-12-14 (ayzek studio kimliği)

## Bağlam
İlk arayüz legacy palet ve yerleşimini taşıyordu: 10–11px yazılar, ekranın yarısını kaplayan komut paneli, emoji simgeler, stilsiz `select`'ler, mobilde taşan üst menü ve tablolar.

## Karar
- **Tasarım dili:** film stüdyosu. Nötr gri zemin (üretilen görselin rengini boyamaz) + tek vurgu kroma mavisi (`#2456e6`). Tek aile Archivo (`@fontsource-variable`, kendi paketimizden; dış CDN yok): gövde normal genişlikte, marka ve sayfa başlıkları geniş (%125). Gövde 14px, en küçük yazı 12px. Büyük harf etiket yok. Köşe yarıçapı hiyerarşisi: çip 4px, kontrol 6px, panel 10px.
- **İmza öğe:** boş sahnedeki **kroma perdesi**: seçili en-boy oranında durur, yazılan istemi ve ayarları gösterir, oran değişince biçim değiştirir. İş durumu "tally ışığı" korunur (çalışan = mavi nabız, biten = yeşil).
- **Gezinme:** `lg` ve üstünde solda ince ray (üst çubuk yok; yükseklik dikey videoya kalır), altında üst çubuk + hamburger.
- **Stüdyo:** `lg` ve üstünde geçmiş (küçük görselli) | sahne | ayarlar paneli; "Üret" düğmesi ve tahmini maliyet panelde sabit. `lg` altında geçmiş çekmeceye iner, "Oluştur / Sonuç" sekmeleri gelir.
- **Galeri:** kırpma yok; her çıktı kendi oranında, sabit satır yüksekliğinde dizilir.
- **Duyarlılık:** tablolar yatay kaydırılır; modallar mobilde tam ekran, Katalog ayrıntısı alt sayfa; dokunmatikte hedefler ≥44px, girdi 16px (iOS yakınlaştırması yok).
- **Erişilebilirlik:** görünür klavye odağı, `aria-*` rolleri (radiogroup, tab, dialog), `prefers-reduced-motion`, Esc ile kapanma, renk dışında durum göstergeleri (simge/metin).
- Bileşen CSS'i `@layer components` içindedir; böylece Tailwind yardımcı sınıfları (`hidden`, `lg:hidden`) ezilmez.
- Simgeler tek bir satır içi SVG bileşeninden (`components/Icon.tsx`), marka işareti `components/Brand.tsx` (ve `public/favicon.svg`); emoji kullanılmaz.

## Sonuçlar
+ Sonuç görseli tam boyutta görünür; 390/1024/1440px headless Chrome'da yatay taşma yok.
− Editörde sahne sıralama hâlâ ↑/↓ düğmeleriyle (sürükle-bırak yok).
