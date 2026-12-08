#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# 模块叶子仓独立门禁（ADR-0032 P5 / ADR-0034 裁定 4）。
# 模块 crate 以 path 依赖 ../../base/... 跨叶引用基座，独立克隆无法离线 cargo；
# 本门禁只判本仓可判的面：TOML/JSON 可解析、manifest/组合件/原子件对得上、
# 六段 src 入口齐全、追踪面无本机绝对路径与构建产物。跨仓判据（总线主题登记、
# 与基座的依赖边、模块集合钉数）留在伞仓聚合门 tools/ci/check.sh。
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)" || {
  echo "ERROR: 无法定位模块仓根" >&2
  exit 1
}
fail=0

if ! command -v python3 >/dev/null 2>&1; then
  echo "FAIL  模块叶门禁需要 python3（tomllib 3.11+）" >&2
  exit 1
fi

if python3 - "$root" <<'PY'
import json
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
name = root.name
bad = []

for path in sorted(root.rglob("*.toml")):
    if any(part in {"target", "build", "__pycache__"} for part in path.parts):
        continue
    try:
        tomllib.loads(path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        bad.append(f"{path.relative_to(root)}: {exc}")
for path in sorted(root.rglob("*.json")):
    try:
        json.loads(path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        bad.append(f"{path.relative_to(root)}: {exc}")

REQUIRED = ("README.md", "Cargo.toml", "module.toml", "config.toml", "composite.toml")
for rel in REQUIRED:
    path = root / rel
    if not path.is_file() or path.stat().st_size == 0:
        bad.append(f"缺少或为空: {rel}")

SEGMENTS = ("src/main.rs", "src/app/mod.rs", "src/domain/mod.rs",
            "src/ports/mod.rs", "src/adapters/mod.rs")
for rel in SEGMENTS:
    if not (root / rel).is_file():
        bad.append(f"六段入口缺失: {rel}")

try:
    manifest = tomllib.loads((root / "module.toml").read_text(encoding="utf-8"))
    man = manifest.get("manifest", {})
    if man.get("name") != name:
        bad.append(f"module.toml manifest.name={man.get('name')!r} 与目录名 {name!r} 不符")
    for key in ("schema_version", "version", "type", "lang", "entry"):
        if man.get(key) in (None, ""):
            bad.append(f"module.toml manifest.{key} 缺失")
    if man.get("type") in (None, ""):
        bad.append("module.toml manifest.type 缺失")
    if man.get("lang") not in (None, "rust"):
        bad.append(f"module.toml manifest.lang={man.get('lang')!r} 应为 rust")
    caps = manifest.get("provides", {}).get("capabilities", [])
    if not caps:
        bad.append("module.toml provides.capabilities 为空（能力面打空即门禁失效）")
    for topic in manifest.get("events", {}).get("publishes", []):
        if not str(topic).startswith(f"{name}/"):
            bad.append(f"module.toml publishes 主题前缀不等于 manifest.name: {topic}")
except Exception as exc:  # noqa: BLE001
    bad.append(f"module.toml 读取失败: {exc}")

try:
    composite = tomllib.loads((root / "composite.toml").read_text(encoding="utf-8"))
    comp = composite.get("composite", {})
    if comp.get("name") != name:
        bad.append(f"composite.toml composite.name={comp.get('name')!r} 与目录名 {name!r} 不符")
    atoms = composite.get("assemble", {}).get("atoms", [])
    if not atoms:
        bad.append("composite.toml assemble.atoms 为空（组合件未装配任何原子件）")
    declared = set(atoms)
    on_disk = {p.name for p in (root / "atoms").iterdir() if p.is_dir()} if (root / "atoms").is_dir() else set()
    for missing in sorted(declared - on_disk):
        bad.append(f"composite.toml 声明的原子件目录不存在: atoms/{missing}")
    for orphan in sorted(on_disk - declared):
        bad.append(f"atoms/{orphan} 未在 composite.toml 声明（组合件与原子件账对不上）")
except Exception as exc:  # noqa: BLE001
    bad.append(f"composite.toml 读取失败: {exc}")

atoms_dir = root / "atoms"
if atoms_dir.is_dir():
    for atom in sorted(p for p in atoms_dir.iterdir() if p.is_dir()):
        for piece in ("atom.toml", "assemble.toml", "mech.rs", "private.rs", f"{atom.name}.rs"):
            if not (atom / piece).is_file():
                bad.append(f"原子件五件套缺件: atoms/{atom.name}/{piece}")
        try:
            am = tomllib.loads((atom / "atom.toml").read_text(encoding="utf-8"))
            if am.get("atom", {}).get("name") != atom.name:
                bad.append(f"atoms/{atom.name}/atom.toml atom.name={am.get('atom', {}).get('name')!r} 与目录名不符")
            if not am.get("provides", {}).get("slots"):
                bad.append(f"atoms/{atom.name}/atom.toml provides.slots 为空")
        except Exception as exc:  # noqa: BLE001
            bad.append(f"atoms/{atom.name}/atom.toml 读取失败: {exc}")
else:
    bad.append("缺少 atoms/ 目录")

try:
    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    if cargo.get("package", {}).get("name") != name:
        bad.append(f"Cargo.toml package.name={cargo.get('package', {}).get('name')!r} 与目录名不符")
    if "workspace" not in cargo:
        bad.append("Cargo.toml 缺 [workspace]（模块是独立工程，不吃 base/runtime 继承）")
except Exception as exc:  # noqa: BLE001
    bad.append(f"Cargo.toml 读取失败: {exc}")

if bad:
    print("\n".join(f"  {item}" for item in bad))
    sys.exit(1)
print(f"PASS  {name} 模块清单/组合件/原子件/六段入口对得上，TOML/JSON 可解析")
PY
then
  :
else
  echo "FAIL  模块仓结构与语法"
  fail=1
fi

if git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  if git -C "$root" ls-files -z -- . | while IFS= read -r -d '' f; do
      [ -e "$root/$f" ] || printf '%s\n' "$f"
    done | head -5 | grep -q .; then
    echo "FAIL  模块仓索引与文件对不上（追踪了不存在的文件）"
    fail=1
  fi

  if git -C "$root" grep -IE -n -e '/Users/[A-Za-z0-9._-]+/' -e 'C:\\Users\\' -- . >/dev/null 2>&1; then
    echo "FAIL  模块仓追踪面含本机绝对路径"
    fail=1
  else
    echo "PASS  模块仓追踪面无本机绝对路径"
  fi

  hy_bad=0
  hy_out="$(git -C "$root" ls-files -- . | grep -E '(^|/)(target|build|node_modules)/' | head -5)"
  if [ -n "$hy_out" ]; then
    echo "FAIL  模块仓追踪面含构建目录（target/build/node_modules）:"
    printf '%s\n' "$hy_out"
    hy_bad=1
  fi
  hy_out="$(git -C "$root" status --porcelain --untracked-files=normal -- '*.rs' '*.toml' '*.py' '*.json' '*.sh' | grep '^??' | head -5)"
  if [ -n "$hy_out" ]; then
    echo "FAIL  模块仓源码未入册（度量/构建会漏）:"
    printf '%s\n' "$hy_out"
    hy_bad=1
  fi
  if [ "$hy_bad" -eq 0 ]; then
    echo "PASS  模块仓面卫生（无构建目录/无未入册源码）"
  else
    fail=1
  fi
else
  echo "FAIL  模块仓不在 git 工作树内（门禁拒绝在无法核对的面放行）"
  fail=1
fi

if [ "$fail" -eq 0 ]; then
  echo "PASS  模块叶子仓独立门禁通过"
else
  echo "FAIL  模块叶子仓独立门禁存在失败项" >&2
fi
exit "$fail"
