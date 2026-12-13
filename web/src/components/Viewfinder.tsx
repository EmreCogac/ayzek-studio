// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
// Boş sahne: seçili en-boy oranında kroma perdesi. İstem yazıldıkça perdede görünür; oran değişince perde biçim değiştirir.
import type { CSSProperties } from "react";

/** Perde takip işaretleri; konumlar yüzde. */
export function ScreenMarks({ at }: { at: [number, number][] }) {
  return <>{at.map(([x, y]) => <span key={`${x}-${y}`} className="screen-mark" style={{ left: `${x}%`, top: `${y}%` }} />)}</>;
}

export function ratioNumber(ar: string | null): number {
  const m = ar?.match(/^(\d+(?:\.\d+)?):(\d+(?:\.\d+)?)$/);
  const r = m ? Number(m[1]) / Number(m[2]) : NaN;
  return Number.isFinite(r) && r > 0 ? r : 16 / 9;
}

export function Viewfinder({ aspect, prompt, specs }: { aspect: string | null; prompt: string; specs: string[] }) {
  return (
    <div className="screen-fit h-full w-full">
      <div className="screen" style={{ "--ratio": ratioNumber(aspect) } as CSSProperties}>
        <ScreenMarks at={[[18, 22], [82, 22], [18, 76], [82, 76]]} />
        <div className="flex min-h-0 flex-1 items-center justify-center overflow-hidden px-8 pt-8 text-center">
          {prompt ? (
            <p className="line-clamp-6 max-w-xl break-words text-base font-medium leading-relaxed sm:text-lg">{prompt}</p>
          ) : (
            <h1 className="wordmark max-w-md text-xl !leading-tight sm:text-3xl">Ne üretmek istiyorsunuz?</h1>
          )}
        </div>
        <div className="flex shrink-0 flex-wrap items-center justify-center gap-x-4 gap-y-1 px-8 pb-7 pt-3 text-xs font-semibold tabular-nums">
          {specs.map((s) => <span key={s}>{s}</span>)}
        </div>
      </div>
    </div>
  );
}
