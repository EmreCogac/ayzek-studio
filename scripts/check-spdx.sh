#!/usr/bin/env bash
# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# SPDX-FileCopyrightText: 2026 ayzek-studio contributors
# Her kaynak dosya SPDX başlığı taşımalı (ADR-0018). Eksik varsa listeler ve 1 ile çıkar.
set -u
cd "$(dirname "$0")/.."
missing=0
while IFS= read -r f; do
  if ! head -n 5 "$f" | grep -q "SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0"; then
    echo "SPDX eksik: $f"
    missing=$((missing+1))
  fi
done < <(git ls-files '*.rs' '*.ts' '*.tsx' '*.sql' '*.yml' '*.yaml' '*.toml' '*.sh' '*.css' 'Dockerfile' | grep -v -e '^web/src/vite-env' -e '^\.github/' -e '^docs/')
if [ "$missing" -eq 0 ]; then
  echo "SPDX tamam"
else
  echo "$missing dosyada SPDX başlığı yok"
  exit 1
fi
