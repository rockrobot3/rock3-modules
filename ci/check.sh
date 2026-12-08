#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# modules 管理仓门禁（ADR-0032 裁定 6）。
# 只判本域清单与叶子在位，再把每个叶子的独立门禁聚合起来；
# 不复制任何模块内部判据（那些住各叶 ci/check.sh）。
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)" || {
  echo "ERROR: 无法定位 modules 管理仓根" >&2
  exit 1
}
fail=0

if ! command -v python3 >/dev/null 2>&1; then
  echo "FAIL  管理仓门禁需要 python3" >&2
  exit 1
fi

if ! python3 - "$root" <<'PY'
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
bad = []
manifest = root / "modules.toml"
if not manifest.is_file():
    print("  modules.toml 不存在")
    sys.exit(1)
try:
    data = tomllib.loads(manifest.read_text(encoding="utf-8"))
except Exception as exc:  # noqa: BLE001
    print(f"  modules.toml 解析失败: {exc}")
    sys.exit(1)

repo = data.get("repo", {})
if repo.get("kind") != "manager":
    bad.append(f"modules.toml [repo].kind={repo.get('kind')!r} 应为 manager")
leaves = data.get("leaf") or {}
if not leaves:
    bad.append("modules.toml 无 [leaf.*] 条目")

seen_names = set()
seen_paths = set()
for key, leaf in leaves.items():
    name = leaf.get("name", key)
    url = leaf.get("url", "")
    rel = str(leaf.get("path", ""))
    if not name or not rel or not url:
        bad.append(f"{key}: 叶子缺 name/path/url")
        continue
    if not url.startswith("git@"):
        bad.append(f"{name}: AtomGit 地址必须是 SSH，实际 {url}")
    if rel.startswith("/") or ".." in pathlib.PurePosixPath(rel).parts:
        bad.append(f"{name}: 叶子路径必须是仓内相对路径，实际 {rel!r}")
        continue
    if name in seen_names:
        bad.append(f"重复叶名 {name}")
    if rel in seen_paths:
        bad.append(f"重复叶路径 {rel}")
    seen_names.add(name)
    seen_paths.add(rel)
    leaf_dir = root / rel
    if not leaf_dir.is_dir():
        bad.append(f"{name}: 挂载路径不存在 {rel}")
    if not (leaf_dir / "ci" / "check.sh").is_file():
        bad.append(f"{name}: 缺少独立门禁 {rel}/ci/check.sh")

if not (root / "README.md").is_file():
    bad.append("管理仓缺少 README.md")

if bad:
    print("\n".join(f"  {item}" for item in bad))
    sys.exit(1)
print(f"PASS  modules.toml 声明 {len(leaves)} 个叶子，路径/远端/门禁在位")
PY
then
  echo "FAIL  modules 管理仓清单"
  fail=1
fi

for leaf in "$root"/rr3-*/ci/check.sh; do
  [ -f "$leaf" ] || continue
  name="$(basename "$(dirname "$(dirname "$leaf")")")"
  echo "=== 模块叶门禁：$name ==="
  if ! bash "$leaf"; then
    fail=1
  fi
done

if [ "$fail" -eq 0 ]; then
  echo "PASS  modules 管理仓门禁通过"
else
  echo "FAIL  modules 管理仓门禁存在失败项" >&2
fi
exit "$fail"
