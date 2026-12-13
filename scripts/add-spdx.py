# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# SPDX-FileCopyrightText: 2026 ayzek-studio contributors
"""Eksik SPDX başlıklarını ekler (ADR-0018). Kullanım: python scripts/add-spdx.py"""
import subprocess
import sys

LIC = "SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0"
CPR = "SPDX-FileCopyrightText: 2026 ayzek-studio contributors"
STYLES = {".rs": "// ", ".ts": "// ", ".tsx": "// ", ".sql": "-- ", ".toml": "# ", ".yml": "# ", ".yaml": "# ", ".sh": "# ", ".py": "# "}

files = subprocess.check_output(["git", "ls-files", "-co", "--exclude-standard"], text=True).split("\n")
changed = 0
for f in files:
    if not f or f.startswith(("docs/", ".github/")) or "package-lock" in f or f.endswith("vite-env.d.ts"):
        continue
    ext = "." + f.rsplit(".", 1)[-1] if "." in f.rsplit("/", 1)[-1] else ""
    name = f.rsplit("/", 1)[-1]
    if name == "Dockerfile":
        pre = "# "
    elif ext == ".css":
        pre = None
    elif ext in STYLES:
        pre = STYLES[ext]
    else:
        continue
    try:
        s = open(f, encoding="utf-8").read()
    except Exception:
        continue
    if LIC in "\n".join(s.split("\n")[:5]):
        continue
    shebang = ""
    if s.startswith("#!"):
        shebang, s = s.split("\n", 1)
        shebang += "\n"
    head = f"/* {LIC} */\n/* {CPR} */\n" if pre is None else f"{pre}{LIC}\n{pre}{CPR}\n"
    open(f, "w", encoding="utf-8", newline="\n").write(shebang + head + s)
    changed += 1
print(f"{changed} dosyaya SPDX başlığı eklendi")
sys.exit(0)
