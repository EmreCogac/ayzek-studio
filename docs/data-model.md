# Veri Modeli (tek organizasyon, USD maliyet kaydı)

Durum: **Kabul edildi (ADR-0000).** PostgreSQL 16; migration'lar `crates/app/migrations/` (0001 çekirdek, 0002 editör, 0003 avatar, 0004 assist). Gerçek DDL migration dosyalarındadır; bu doküman haritadır.

**Kurallar:** `uuid` v7 anahtarlar (app üretir; `*_events/cost_records/audit_log` `bigserial`); **tenant_id yok** (tek org); para `*_usd_micro bigint`; zaman `timestamptz`; enum = `text`+`CHECK`; kullanıcıya görünür kayıtlarda soft-delete, `cost_records/job_events/audit_log/consent_records` silinmez; sağlayıcı URL'leri yalnızca `asset_provider_urls`'te.

## 1. Kimlik ve sırlar
```mermaid
erDiagram
    organization ||--o{ users : "üyeler"
    users ||--o{ refresh_tokens : "oturum"
    users ||--o{ api_keys : "API key"
    users ||--o{ invitations : "davet eden"
    organization { smallint id PK "hep 1" text name jsonb settings "approval_threshold, moderation, consent_texts, delete_provider_media" }
    users { uuid id PK text email UK text password_hash text role "owner|admin|member" text status timestamptz last_login_at }
    invitations { uuid id PK text email text role bytea token_hash UK timestamptz expires_at timestamptz accepted_at }
    refresh_tokens { uuid id PK uuid user_id FK uuid family_id bytea token_hash UK timestamptz expires_at timestamptz revoked_at }
    api_keys { uuid id PK uuid user_id FK text prefix UK bytea key_hash text_array scopes timestamptz revoked_at }
    provider_credentials { uuid id PK text provider_id UK bytea ciphertext bytea nonce int key_version text last4 }
    audit_log { bigint id PK uuid actor_user_id text action text target_type uuid target_id jsonb meta }
```
## 2. Registry ve routing
```mermaid
erDiagram
    providers ||--o{ provider_models : "sağlar"
    provider_models ||--o{ model_schema_versions : "şema sürümleri"
    provider_models ||--o| model_admin_settings : "admin ayarı"
    routing_policies ||--o{ routing_policy_steps : "sıralı fallback"
    provider_models ||--o{ routing_policy_steps : "aday"
    providers { text id PK boolean enabled text mode jsonb config timestamptz last_catalog_sync_at }
    provider_models { uuid id PK text provider_id FK text name text category text family text_array capabilities jsonb capability_traits text quality_tier bigint list_cost_usd_micro boolean dynamic_pricing boolean estimate_supported boolean coming_soon timestamptz removed_at text list_hash uuid current_schema_id }
    model_schema_versions { uuid id PK uuid provider_model_id FK int version text raw_hash jsonb raw_schema jsonb form_schema jsonb diff_from_prev }
    model_admin_settings { uuid provider_model_id PK boolean hidden text display_name_override text category_override text_array default_for_capabilities }
    routing_policies { uuid id PK text capability text quality_tier bigint max_price_usd_micro boolean active }
    routing_policy_steps { uuid policy_id PK int position PK uuid provider_model_id FK }
    provider_balance_snapshots { bigint id PK text provider_id bigint balance_usd_micro }
```
## 3. Asset, job, kuyruk
```mermaid
erDiagram
    assets ||--o{ asset_provider_urls : "cache"
    jobs ||--o{ job_assets : "girdi/çıktı"
    assets ||--o{ job_assets : "kullanım"
    jobs ||--o{ jobs : "parent"
    jobs ||--o{ job_events : "olaylar"
    jobs ||--o{ job_attempts : "denemeler"
    jobs ||--o{ tasks : "kuyruk"
    jobs ||--o{ cost_records : "maliyet"
    assets { uuid id PK uuid owner_user_id text kind text mime bigint size_bytes int duration_ms int width int height numeric fps bytea sha256 text storage_key uuid thumbnail_asset_id text source text moderation_status timestamptz deleted_at }
    asset_provider_urls { uuid asset_id PK text provider_id PK text url timestamptz expires_at }
    jobs { uuid id PK uuid user_id text kind "generation|render|flow|local" uuid parent_job_id uuid billing_job_id text capability text provider_id uuid provider_model_id uuid schema_version_id jsonb input text status "queued|awaiting_approval|preparing|submitting|submitted|running|mirroring|completed|failed|cancelled" text approval_state text external_id text error_code bigint cost_estimate_usd_micro bigint cost_actual_usd_micro jsonb result jsonb flow_state text child_key text idempotency_key }
    job_assets { uuid job_id PK text direction PK text role PK int position PK uuid asset_id FK }
    job_events { bigint id PK uuid job_id FK text from_status text to_status jsonb detail }
    job_attempts { uuid id PK uuid job_id FK int attempt_no text outcome bigint cost_usd_micro }
    tasks { uuid id PK text kind uuid job_id jsonb payload timestamptz run_at text state int attempts text locked_by timestamptz locked_until text dedupe_key UK }
    webhook_receipts { uuid id PK uuid job_id bytea body_sha256 }
    idempotency_records { text key PK uuid user_id PK bytea request_hash jsonb response }
    moderation_results { uuid id PK uuid asset_id text verdict boolean nsfw jsonb flags bigint cost_usd_micro }
```
## 4. Maliyet (`costs`)
```mermaid
erDiagram
    jobs ||--o{ cost_records : "kayıt"
    cost_records { bigint id PK uuid job_id FK uuid user_id text provider_id text model_name text capability text kind "estimate|actual|adjustment" bigint amount_usd_micro text source jsonb meta }
    budgets { uuid id PK text scope "global|user|provider|model" text scope_key text period "daily|weekly|monthly" bigint limit_usd_micro text mode "warn|block|approve" boolean active }
```
Onay eşiği `organization.settings.approval_threshold_usd_micro`. Invariant: `jobs.cost_actual_usd_micro = Σ cost_records(actual+adjustment)` (alt job'lar `billing_job_id` ile ebeveyne toplanır).

## 5. Editör (Faz 2) — `edit_projects, edit_scenes (geçiş "sonraki sahneye" sütunlarında), edit_overlays, edit_renders`
## 6. Avatar (Faz 3) — `avatars, avatar_assets, voice_profiles, avatar_loras, consent_records (çoklu, konu bazlı), avatar_generations`
## 7. Assist (Faz 4) — `ad_scripts`
Ayrıntılı sütunlar için ilgili migration dosyaları.
