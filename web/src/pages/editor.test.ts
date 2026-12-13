// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { describe, expect, it } from "vitest";
import { planTotal, sceneMs } from "./Editor";

const scene = { asset_id: "a", trim_in_ms: 0, trim_out_ms: null, reverse: false, speed: 1, volume: 1, muted: false, transition: "none", transition_ms: 0 };

describe("editör süre hesabı (sunucudaki media::offsets ile aynı formül)", () => {
  it("toplam = Σ sahne − Σ geçiş", () => {
    expect(planTotal([4000, 3000, 5000], [500, 1000])).toBe(10_500);
    expect(planTotal([2000, 2000], [0])).toBe(4000);
    expect(planTotal([], [])).toBe(0);
  });
  it("geçiş komşu sahnelerin yarısıyla sınırlanır", () => {
    expect(planTotal([1000, 4000], [1500])).toBe(4500);
  });
  it("kırpma ve hız uygulanır", () => {
    expect(sceneMs(10_000, { ...scene, trim_in_ms: 2000, trim_out_ms: 6000 })).toBe(4000);
    expect(sceneMs(10_000, { ...scene, trim_out_ms: 8000, speed: 2 })).toBe(4000);
    expect(sceneMs(10_000, { ...scene, trim_out_ms: 4000, speed: 0.5 })).toBe(8000);
    expect(sceneMs(5_000, { ...scene, trim_out_ms: 99_000 })).toBe(5000);
  });
});
