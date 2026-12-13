-- SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
-- SPDX-FileCopyrightText: 2026 ayzek-studio contributors
-- Faz 1 çekirdek şema (tek organizasyon, USD maliyet kaydı). Bkz. docs/data-model.md

CREATE OR REPLACE FUNCTION set_updated_at() RETURNS trigger AS $$
BEGIN NEW.updated_at = now(); RETURN NEW; END; $$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION forbid_mutation() RETURNS trigger AS $$
BEGIN RAISE EXCEPTION 'tablo yalnızca eklemeye açıktır: %', TG_TABLE_NAME; END; $$ LANGUAGE plpgsql;

-- ───────── Kimlik ─────────
CREATE TABLE organization (
  id smallint PRIMARY KEY DEFAULT 1 CHECK (id = 1),
  name text NOT NULL,
  settings jsonb NOT NULL DEFAULT '{}'::jsonb,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
  id uuid PRIMARY KEY,
  email text NOT NULL,
  password_hash text NOT NULL,
  display_name text NOT NULL DEFAULT '',
  role text NOT NULL CHECK (role IN ('owner','admin','member')),
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active','disabled')),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  last_login_at timestamptz
);
CREATE UNIQUE INDEX users_email_lower_uq ON users (lower(email));
CREATE TRIGGER users_updated BEFORE UPDATE ON users FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE invitations (
  id uuid PRIMARY KEY,
  email text NOT NULL,
  role text NOT NULL CHECK (role IN ('admin','member')),
  token_hash bytea NOT NULL UNIQUE,
  invited_by uuid NOT NULL REFERENCES users(id),
  expires_at timestamptz NOT NULL,
  accepted_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE refresh_tokens (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  family_id uuid NOT NULL,
  token_hash bytea NOT NULL UNIQUE,
  expires_at timestamptz NOT NULL,
  revoked_at timestamptz,
  replaced_by uuid,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX refresh_tokens_family_idx ON refresh_tokens (family_id);

CREATE TABLE api_keys (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name text NOT NULL,
  prefix text NOT NULL UNIQUE,
  key_hash bytea NOT NULL,
  scopes text[] NOT NULL DEFAULT '{}',
  last_used_at timestamptz,
  expires_at timestamptz,
  revoked_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE provider_credentials (
  id uuid PRIMARY KEY,
  provider_id text NOT NULL UNIQUE,
  ciphertext bytea NOT NULL,
  nonce bytea NOT NULL,
  key_version int NOT NULL DEFAULT 1,
  last4 text NOT NULL,
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active','revoked','invalid')),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE audit_log (
  id bigserial PRIMARY KEY,
  actor_user_id uuid,
  action text NOT NULL,
  target_type text,
  target_id text,
  meta jsonb NOT NULL DEFAULT '{}'::jsonb,
  at timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER audit_log_immutable BEFORE UPDATE OR DELETE ON audit_log FOR EACH ROW EXECUTE FUNCTION forbid_mutation();

-- ───────── Registry ─────────
CREATE TABLE providers (
  id text PRIMARY KEY,
  display_name text NOT NULL,
  enabled boolean NOT NULL DEFAULT true,
  mode text NOT NULL DEFAULT 'live' CHECK (mode IN ('sandbox','live')),
  config jsonb NOT NULL DEFAULT '{}'::jsonb,
  last_catalog_sync_at timestamptz,
  last_balance_usd_micro bigint,
  balance_checked_at timestamptz
);

CREATE TABLE provider_models (
  id uuid PRIMARY KEY,
  provider_id text NOT NULL REFERENCES providers(id),
  name text NOT NULL,
  description text NOT NULL DEFAULT '',
  category text NOT NULL DEFAULT '',
  family text NOT NULL DEFAULT '',
  group_of text NOT NULL DEFAULT '',
  capabilities text[] NOT NULL DEFAULT '{}',
  capability_traits jsonb NOT NULL DEFAULT '{}'::jsonb,
  quality_tier text NOT NULL DEFAULT 'unknown' CHECK (quality_tier IN ('best','balanced','fast','budget','unknown')),
  quality_tier_source text NOT NULL DEFAULT 'none',
  list_cost_usd_micro bigint,
  dynamic_pricing boolean NOT NULL DEFAULT false,
  estimate_supported boolean NOT NULL DEFAULT false,
  endpoint text NOT NULL DEFAULT '',
  input_fields text[] NOT NULL DEFAULT '{}',
  required_fields text[] NOT NULL DEFAULT '{}',
  enabled_upstream boolean NOT NULL DEFAULT true,
  coming_soon boolean NOT NULL DEFAULT false,
  removed_at timestamptz,
  list_hash text NOT NULL DEFAULT '',
  current_schema_id uuid,
  first_seen_at timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz NOT NULL DEFAULT now(),
  schema_fetched_at timestamptz,
  UNIQUE (provider_id, name)
);
CREATE INDEX provider_models_caps_gin ON provider_models USING gin (capabilities);
CREATE INDEX provider_models_category_idx ON provider_models (category);

CREATE TABLE model_schema_versions (
  id uuid PRIMARY KEY,
  provider_model_id uuid NOT NULL REFERENCES provider_models(id),
  version int NOT NULL,
  raw_hash text NOT NULL,
  raw_schema jsonb NOT NULL,
  form_schema jsonb NOT NULL,
  output_schema jsonb NOT NULL DEFAULT '{}'::jsonb,
  diff_from_prev jsonb,
  fetched_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (provider_model_id, version)
);
ALTER TABLE provider_models ADD CONSTRAINT provider_models_schema_fk
  FOREIGN KEY (current_schema_id) REFERENCES model_schema_versions(id) DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE model_admin_settings (
  provider_model_id uuid PRIMARY KEY REFERENCES provider_models(id),
  hidden boolean NOT NULL DEFAULT false,
  display_name_override text,
  category_override text,
  default_for_capabilities text[] NOT NULL DEFAULT '{}',
  capability_overrides text[]
);

CREATE TABLE routing_policies (
  id uuid PRIMARY KEY,
  capability text NOT NULL,
  quality_tier text,
  max_price_usd_micro bigint,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE routing_policy_steps (
  policy_id uuid NOT NULL REFERENCES routing_policies(id) ON DELETE CASCADE,
  position int NOT NULL,
  provider_model_id uuid NOT NULL REFERENCES provider_models(id),
  PRIMARY KEY (policy_id, position)
);

CREATE TABLE provider_balance_snapshots (
  id bigserial PRIMARY KEY,
  provider_id text NOT NULL REFERENCES providers(id),
  balance_usd_micro bigint,
  at timestamptz NOT NULL DEFAULT now()
);

-- ───────── Asset'ler ─────────
CREATE TABLE assets (
  id uuid PRIMARY KEY,
  owner_user_id uuid REFERENCES users(id),
  kind text NOT NULL CHECK (kind IN ('image','video','audio','text','other')),
  mime text NOT NULL,
  name text NOT NULL DEFAULT '',
  size_bytes bigint NOT NULL,
  duration_ms int,
  width int,
  height int,
  fps double precision,
  has_audio boolean,
  sha256 text NOT NULL,
  storage_key text NOT NULL,
  thumbnail_asset_id uuid,
  source text NOT NULL CHECK (source IN ('upload','job_output','edit_render','derived')),
  source_job_id uuid,
  moderation_status text NOT NULL DEFAULT 'skipped' CHECK (moderation_status IN ('pending','clean','flagged','blocked','skipped')),
  created_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz
);
CREATE INDEX assets_owner_idx ON assets (owner_user_id, created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX assets_sha_idx ON assets (sha256);

CREATE TABLE asset_provider_urls (
  asset_id uuid NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
  provider_id text NOT NULL,
  url text NOT NULL,
  expires_at timestamptz NOT NULL,
  PRIMARY KEY (asset_id, provider_id)
);

CREATE TABLE moderation_results (
  id uuid PRIMARY KEY,
  asset_id uuid REFERENCES assets(id),
  subject_hash text,
  kind text NOT NULL,
  provider_id text,
  verdict text NOT NULL CHECK (verdict IN ('clean','flagged','blocked')),
  nsfw boolean NOT NULL DEFAULT false,
  flags jsonb NOT NULL DEFAULT '{}'::jsonb,
  cost_usd_micro bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now()
);

-- ───────── Job'lar ─────────
CREATE TABLE jobs (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES users(id),
  kind text NOT NULL DEFAULT 'generation' CHECK (kind IN ('generation','render','flow','local')),
  title text NOT NULL DEFAULT '',
  parent_job_id uuid REFERENCES jobs(id),
  billing_job_id uuid REFERENCES jobs(id),
  capability text,
  provider_id text REFERENCES providers(id),
  provider_model_id uuid REFERENCES provider_models(id),
  model_name text,
  schema_version_id uuid REFERENCES model_schema_versions(id),
  input jsonb NOT NULL DEFAULT '{}'::jsonb,
  status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','awaiting_approval','preparing','submitting','submitted','running','mirroring','completed','failed','cancelled')),
  approval_state text NOT NULL DEFAULT 'none' CHECK (approval_state IN ('none','pending','approved','rejected')),
  approved_by uuid REFERENCES users(id),
  external_id text,
  error_code text,
  error_message text,
  cost_estimate_usd_micro bigint,
  cost_actual_usd_micro bigint,
  result jsonb,
  flow_kind text,
  flow_state jsonb,
  flow_version int NOT NULL DEFAULT 1,
  child_key text,
  idempotency_key text,
  attempts int NOT NULL DEFAULT 0,
  fallback_used boolean NOT NULL DEFAULT false,
  submitted_at timestamptz,
  started_at timestamptz,
  completed_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz
);
CREATE INDEX jobs_user_idx ON jobs (user_id, created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX jobs_status_idx ON jobs (status, updated_at);
CREATE INDEX jobs_parent_idx ON jobs (parent_job_id);
CREATE UNIQUE INDEX jobs_external_uq ON jobs (provider_id, external_id) WHERE external_id IS NOT NULL;
CREATE UNIQUE INDEX jobs_idem_uq ON jobs (user_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE UNIQUE INDEX jobs_child_uq ON jobs (parent_job_id, child_key) WHERE child_key IS NOT NULL;
CREATE TRIGGER jobs_updated BEFORE UPDATE ON jobs FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE job_assets (
  job_id uuid NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
  direction text NOT NULL CHECK (direction IN ('input','output')),
  role text NOT NULL,
  position int NOT NULL DEFAULT 0,
  asset_id uuid NOT NULL REFERENCES assets(id),
  field_name text,
  PRIMARY KEY (job_id, direction, role, position)
);
CREATE INDEX job_assets_asset_idx ON job_assets (asset_id);

CREATE TABLE job_events (
  id bigserial PRIMARY KEY,
  job_id uuid NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
  user_id uuid NOT NULL,
  from_status text,
  to_status text NOT NULL,
  detail jsonb NOT NULL DEFAULT '{}'::jsonb,
  at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX job_events_job_idx ON job_events (job_id, id);
CREATE INDEX job_events_user_idx ON job_events (user_id, id);

CREATE OR REPLACE FUNCTION notify_job_event() RETURNS trigger AS $$
BEGIN
  PERFORM pg_notify('job_events', json_build_object('event_id', NEW.id, 'job_id', NEW.job_id, 'user_id', NEW.user_id)::text);
  RETURN NEW;
END; $$ LANGUAGE plpgsql;
CREATE TRIGGER job_events_notify AFTER INSERT ON job_events FOR EACH ROW EXECUTE FUNCTION notify_job_event();

CREATE TABLE job_attempts (
  id uuid PRIMARY KEY,
  job_id uuid NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
  attempt_no int NOT NULL,
  provider_model_id uuid REFERENCES provider_models(id),
  model_name text,
  outcome text NOT NULL,
  detail text,
  cost_usd_micro bigint NOT NULL DEFAULT 0,
  duration_ms int,
  at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE tasks (
  id uuid PRIMARY KEY,
  kind text NOT NULL,
  job_id uuid REFERENCES jobs(id) ON DELETE CASCADE,
  payload jsonb NOT NULL DEFAULT '{}'::jsonb,
  run_at timestamptz NOT NULL DEFAULT now(),
  state text NOT NULL DEFAULT 'ready' CHECK (state IN ('ready','running','done','dead')),
  attempts int NOT NULL DEFAULT 0,
  max_attempts int NOT NULL DEFAULT 5,
  locked_by text,
  locked_until timestamptz,
  dedupe_key text,
  last_error text,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX tasks_ready_idx ON tasks (run_at) WHERE state = 'ready';
CREATE UNIQUE INDEX tasks_dedupe_uq ON tasks (dedupe_key) WHERE dedupe_key IS NOT NULL AND state IN ('ready','running');
CREATE OR REPLACE FUNCTION notify_task_ready() RETURNS trigger AS $$
BEGIN PERFORM pg_notify('task_ready', ''); RETURN NEW; END; $$ LANGUAGE plpgsql;
CREATE TRIGGER tasks_notify AFTER INSERT ON tasks FOR EACH ROW EXECUTE FUNCTION notify_task_ready();

CREATE TABLE webhook_receipts (
  id uuid PRIMARY KEY,
  provider_id text NOT NULL,
  job_id uuid REFERENCES jobs(id) ON DELETE CASCADE,
  body_sha256 text NOT NULL,
  received_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (job_id, body_sha256)
);

CREATE TABLE idempotency_records (
  user_id uuid NOT NULL,
  key text NOT NULL,
  request_hash text NOT NULL,
  response jsonb,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, key)
);

-- ───────── Maliyet (costs) ─────────
CREATE TABLE cost_records (
  id bigserial PRIMARY KEY,
  job_id uuid REFERENCES jobs(id),
  user_id uuid,
  provider_id text,
  model_name text,
  capability text,
  kind text NOT NULL CHECK (kind IN ('estimate','actual','adjustment')),
  amount_usd_micro bigint NOT NULL,
  source text NOT NULL DEFAULT '',
  meta jsonb NOT NULL DEFAULT '{}'::jsonb,
  at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX cost_records_at_idx ON cost_records (at);
CREATE INDEX cost_records_job_idx ON cost_records (job_id);
CREATE TRIGGER cost_records_immutable BEFORE UPDATE OR DELETE ON cost_records FOR EACH ROW EXECUTE FUNCTION forbid_mutation();

CREATE TABLE budgets (
  id uuid PRIMARY KEY,
  scope text NOT NULL CHECK (scope IN ('global','user','provider','model')),
  scope_key text NOT NULL DEFAULT '',
  period text NOT NULL CHECK (period IN ('daily','weekly','monthly')),
  limit_usd_micro bigint NOT NULL CHECK (limit_usd_micro >= 0),
  mode text NOT NULL CHECK (mode IN ('warn','block','approve')),
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now()
);
