// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
export type Json = null | boolean | number | string | Json[] | { [k: string]: Json };

export type Role = "owner" | "admin" | "member";
export interface User { id: string; email: string; display_name: string; role: Role }

export interface Model {
  id: string; provider_id: string; name: string; display_name: string; description: string; category: string; family: string;
  capabilities: string[]; capability_traits: Record<string, Json>; quality_tier: string; list_cost_usd_micro: number | null;
  dynamic_pricing: boolean; estimate_supported: boolean; coming_soon: boolean; hidden: boolean; endpoint: string; removed_at: string | null;
}
export interface Facet { value: string; count: number }
export interface Facets { categories: Facet[]; tiers: Facet[]; capabilities: Facet[]; providers: Facet[] }

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Schema = Record<string, any>;

export interface Asset {
  id: string; kind: "image" | "video" | "audio" | "text" | "other"; mime: string; name: string; size_bytes: number;
  duration_ms: number | null; width: number | null; height: number | null; fps: number | null; has_audio: boolean | null;
  source: string; moderation_status: string; created_at: string; url: string; thumbnail_url: string | null; source_job_id: string | null;
}

export interface Job {
  id: string; user_id: string; kind: string; title: string; status: string; approval_state: string; capability: string | null;
  provider_id: string | null; model_name: string | null; error_code: string | null; error_message: string | null;
  cost_estimate_usd_micro: number | null; cost_actual_usd_micro: number | null; input: { raw?: Record<string, Json>; canonical?: Record<string, Json>; warnings?: string[]; approval_reason?: string | null };
  result: Record<string, Json> | null; created_at: string; completed_at: string | null; parent_job_id: string | null; fallback_used: boolean;
  inputs: Asset[]; outputs: Asset[];
}

export const ACTIVE = ["queued", "awaiting_approval", "preparing", "submitting", "submitted", "running", "mirroring"];
export const STATUS_TR: Record<string, string> = {
  queued: "Sırada", awaiting_approval: "Onay bekliyor", preparing: "Hazırlanıyor", submitting: "Gönderiliyor", submitted: "Gönderildi",
  running: "Üretiliyor", mirroring: "Kaydediliyor", completed: "Tamamlandı", failed: "Başarısız", cancelled: "İptal edildi",
};
