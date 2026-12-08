#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# rr3-sdk 叶子仓独立门禁（ADR-0032 P7）。
# 判据只有三件，全为本仓可判面：
#   ① 依赖面 = 能力面：deps 恰好 {rr3mod, rr-hal-api}，实现 crate 与外部依赖一律越界；
#   ② 门面不成模块：有 src/lib.rs 且同时重导出两面，不得有 src/main.rs / module.toml；
#   ③ 工作面干净：git 索引无缺件、工作树无未入册或未提交文件。
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)" || {
  echo "ERROR: 无法定位 rr3-sdk 仓根" >&2
  exit 1
}
command -v python3 >/dev/null 2>&1 || {
  echo "FAIL  rr3-sdk 门禁需要 python3（tomllib 3.11+）" >&2
  exit 1
}
fail=0

if ! python3 - "$root" <<'PY'
import pathlib
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
FACE = {"rr3mod", "rr-hal-api"}
bad = []
try:
    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
except Exception as exc:  # noqa: BLE001
    print(f"  Cargo.toml 读取失败: {exc}")
    sys.exit(1)

pkg = cargo.get("package", {})
if pkg.get("name") != "rr3-sdk":
    bad.append(f"Cargo.toml package.name={pkg.get('name')!r} 应为 'rr3-sdk'")
if pkg.get("publish") is not False:
    bad.append("Cargo.toml 缺 publish = false（SDK 随整机发布，不单发 crates.io）")

deps = set(cargo.get("dependencies", {}))
for extra in sorted(deps - FACE):
    bad.append(f"依赖面越过能力面: {extra}（只许 rr3mod / rr-hal-api）")
for miss in sorted(FACE - deps):
    bad.append(f"依赖面缺件: {miss}（门面须两面齐全）")

lib = root / "src" / "lib.rs"
if not lib.is_file():
    bad.append("缺 src/lib.rs（门面是库，不是可执行件）")
else:
    text = lib.read_text(encoding="utf-8")
    for face in ("pub use rr3mod;", "pub use rr_hal_api;"):
        if face not in text:
            bad.append(f"src/lib.rs 未重导出: {face}")
for forbidden in ("src/main.rs", "module.toml"):
    if (root / forbidden).exists():
        bad.append(f"出现 {forbidden}：SDK 不是可部署模块，不得进发布/镜像集合")

if bad:
    print("\n".join(f"  {item}" for item in bad))
    sys.exit(1)
print("PASS  rr3-sdk 依赖面 = 能力面（rr3mod + rr-hal-api，无实现 crate）")
PY
then
  fail=1
fi

if git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  if [ -n "$(git -C "$root" ls-files --deleted -- . | head -1)" ]; then
    echo "FAIL  rr3-sdk 索引追踪了已删除文件"
    fail=1
  fi
  dirty="$(git -C "$root" status --porcelain --untracked-files=all)"
  if [ -n "$dirty" ]; then
    echo "FAIL  rr3-sdk 工作树不干净（未入册/未提交的文件会漏出度量与构建）:"
    printf '%s\n' "$dirty" | head -5
    fail=1
  else
    echo "PASS  rr3-sdk 工作面干净（索引即工作树）"
  fi
else
  echo "FAIL  rr3-sdk 不在 git 工作树内（门禁拒绝在无法核对的面放行）"
  fail=1
fi

if [ "$fail" -eq 0 ]; then
  echo "PASS  rr3-sdk 叶子仓独立门禁通过"
else
  echo "FAIL  rr3-sdk 叶子仓独立门禁存在失败项" >&2
fi
exit "$fail"
