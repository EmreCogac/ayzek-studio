# ADR-0019: `sqlx` çalışma zamanı sorguları ve test veritabanı

- Durum: Kabul edildi · Tarih: 2026-12-02

## Karar
`sqlx::query`/`query_as` (+`#[derive(FromRow)]`) kullanılır; `query!` makroları **yok**. Gerekçe: derleme sırasında DB gerekmez (CI/Docker build basit), `.sqlx` offline dosyası senkron borcu yok. Maliyet: SQL hataları çalışma zamanında/testte yakalanır → **her repository fonksiyonu en az bir DB testiyle** kapsanır.
Testler `TEST_DATABASE_URL` (varsayılan yok) ile gerçek Postgres kullanır; her test kendi geçici veritabanını (`CREATE DATABASE`, migration, test sonu `DROP`) açar (`core::testkit`). Değişken yoksa testler **atlanır** (mesajla); doğrulama koşusunda değişken set edilir.
ADR-0001'deki `query!`/offline ifadeleri bu ADR ile geçersizdir.
