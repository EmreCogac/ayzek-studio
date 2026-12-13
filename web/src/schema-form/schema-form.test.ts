// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
import { describe, expect, it } from "vitest";
import { cleanValues, defaultsOf, missingRequired, orderedFields } from "./SchemaForm";

const schema = {
  type: "object",
  required: ["image_url"],
  "x-order": ["prompt", "image_url", "duration", "secret"],
  properties: {
    prompt: { type: "string" },
    image_url: { type: "string", "x-field": "image" },
    duration: { type: "integer", default: 8, minimum: 1, maximum: 15 },
    secret: { type: "string", "x-hidden": true },
    extra: { type: "boolean", default: true },
  },
};

describe("şema güdümlü form mantığı", () => {
  it("x-order sırasını izler, gizli alanları atar, sırada olmayanları sona ekler", () => {
    expect(orderedFields(schema).map(([k]) => k)).toEqual(["prompt", "image_url", "duration", "extra"]);
    expect(orderedFields(null)).toEqual([]);
  });
  it("varsayılanları önceden doldurur", () => {
    expect(defaultsOf(schema)).toEqual({ duration: 8, extra: true });
  });
  it("boş değerleri atar ve sayı alanlarını sayıya çevirir", () => {
    expect(cleanValues(schema, { prompt: "", image_url: "abc", duration: "6", extra: false })).toEqual({ image_url: "abc", duration: 6, extra: false });
    expect(cleanValues(schema, { image_url: [] })).toEqual({});
  });
  it("zorunlu alan eksikliğini bildirir", () => {
    expect(missingRequired(schema, {})).toEqual(["image_url"]);
    expect(missingRequired(schema, { image_url: "x" })).toEqual([]);
    expect(missingRequired(null, {})).toEqual([]);
  });
});
