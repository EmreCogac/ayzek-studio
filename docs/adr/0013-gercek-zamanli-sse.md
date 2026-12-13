# ADR-0013: Gerçek zamanlı güncelleme — SSE + Postgres LISTEN/NOTIFY

- Durum: Önerildi · Tarih: 2026-12-02
- **Revize (ADR-0000):** `tenant_id`, kredi/cüzdan/ledger ve BYOK kavramları kaldırıldı (tek organizasyon, USD maliyet kaydı — ADR-0007). Metindeki ilgili ifadeleri bu notla okuyun.

## Bağlam
SPEC 3: `/api/jobs/stream` kullanıcıya ait job event'leri. API ve worker ayrı roller/prosesler (`--role api|worker|all`) → worker'ın ürettiği olay API prosesindeki SSE bağlantısına ulaşmalı. Redis yok.
Legacy: istemci 4 sn'de bir `/api/creations` yokluyordu ve sunucu tarafında yoklayıcı da her listede sağlayıcıyı sorguyordu (liste isteği = N dış çağrı).

## Karar
- Durum geçişi transaction'ı içinde `job_events`'e yazar ve `pg_notify('job_events', json{tenant_id,user_id,job_id,event_id})` çağırır (transaction commit olunca gider).
- Her API prosesi **tek** `LISTEN job_events` bağlantısı tutar, bir `broadcast` kanalına dağıtır; SSE istemcileri tenant/kullanıcı filtresiyle bu kanala abone olur.
- `GET /api/jobs/stream` (SSE): olay = `{job_id, status, progress?, output_asset_ids?}`; `id:` alanı `job_events.id`; `Last-Event-ID` ile **kaçırılan olaylar DB'den tekrar oynatılır** (NOTIFY garantisiz, tablo gerçek kaynak). Yaklaşık 15 sn'de bir `:keep-alive` yorumu.
- **Yetki:** tarayıcı `EventSource` header gönderemez → `POST /api/jobs/stream-ticket` (JWT'li) tek kullanımlık 60 sn'lik bilet döner; `GET /api/jobs/stream?ticket=…`. Bilet loglarda maskelenir.
- İlerleme (render yüzdesi) `job_events.detail.progress` olarak seyreltilmiş yazılır (≥ %5 veya ≥ 1 sn).
- LLM token akışı (ADR-0015/Faz 4) **ayrı** SSE uç noktası (`POST /api/assist/*/stream`), job event hattıyla karışmaz.
- İstemci yedeği: SSE kopunca TanStack Query yoklamasına döner (legacy davranışı). **Liste uç noktaları artık sağlayıcıyı sorgulamaz**; durum güncelleme yalnızca worker'ın işidir.

## Alternatifler
- WebSocket: çift yönlü gerek yok; SSE proxy ve yeniden bağlanma açısından daha basit. Reddedildi.
- Yalnızca yoklama: SSE kabul kriteri (SPEC).
- Redis pub/sub: SPEC "zorunlu olmasın".

## Sonuçlar
+ Çok-prosesli dağıtımda doğru; yeniden bağlanmada olay kaybı yok.
− `NOTIFY` payload 8 KB sınırı → yalnızca kimlikler gider, ayrıntı DB'den okunur.
