-- SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
-- SPDX-FileCopyrightText: 2026 ayzek-studio contributors
-- Faz 2: sahne editörü (ADR-0012). Geçişler "sonraki sahneye" sütunlarında tutulur (yetim geçiş olamaz).

CREATE TABLE edit_projects (
  id uuid PRIMARY KEY,
  owner_user_id uuid NOT NULL REFERENCES users(id),
  name text NOT NULL,
  output_settings jsonb NOT NULL DEFAULT '{}'::jsonb,
  music_asset_id uuid REFERENCES assets(id),
  music_settings jsonb NOT NULL DEFAULT '{}'::jsonb,
  status text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','rendering','ready')),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz
);
CREATE INDEX edit_projects_owner_idx ON edit_projects (owner_user_id, updated_at DESC) WHERE deleted_at IS NULL;
CREATE TRIGGER edit_projects_updated BEFORE UPDATE ON edit_projects FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE edit_scenes (
  id uuid PRIMARY KEY,
  project_id uuid NOT NULL REFERENCES edit_projects(id) ON DELETE CASCADE,
  position int NOT NULL,
  source_asset_id uuid NOT NULL REFERENCES assets(id),
  source_job_id uuid REFERENCES jobs(id),
  trim_in_ms int NOT NULL DEFAULT 0 CHECK (trim_in_ms >= 0),
  trim_out_ms int,
  reverse boolean NOT NULL DEFAULT false,
  speed numeric(4,2) NOT NULL DEFAULT 1.0 CHECK (speed BETWEEN 0.5 AND 2.0),
  volume numeric(4,2) NOT NULL DEFAULT 1.0 CHECK (volume BETWEEN 0 AND 2),
  muted boolean NOT NULL DEFAULT false,
  transition_kind text NOT NULL DEFAULT 'none',
  transition_ms int NOT NULL DEFAULT 0,
  UNIQUE (project_id, position)
);

CREATE TABLE edit_overlays (
  id uuid PRIMARY KEY,
  project_id uuid NOT NULL REFERENCES edit_projects(id) ON DELETE CASCADE,
  position int NOT NULL,
  kind text NOT NULL CHECK (kind IN ('text','logo')),
  asset_id uuid REFERENCES assets(id),
  data jsonb NOT NULL DEFAULT '{}'::jsonb,
  UNIQUE (project_id, position)
);

CREATE TABLE edit_renders (
  id uuid PRIMARY KEY,
  project_id uuid NOT NULL REFERENCES edit_projects(id) ON DELETE CASCADE,
  job_id uuid NOT NULL REFERENCES jobs(id),
  profile text NOT NULL CHECK (profile IN ('preview','final')),
  settings_snapshot jsonb NOT NULL,
  output_asset_id uuid REFERENCES assets(id),
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX edit_renders_project_idx ON edit_renders (project_id, created_at DESC);
