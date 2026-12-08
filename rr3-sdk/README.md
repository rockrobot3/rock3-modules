# rr3-sdk —— rr3 对外 SDK 门面

外部消费者只依赖本 crate，即可拿到与模块自用同源的两面：

| 面 | crate | 内容 |
|---|---|---|
| 模块骨架 | `rr3mod` | bootstrap / serve / Dispatcher 编排 |
| 能力面契约 | `rr-hal-api` | trait 同步签名 + 值类型 + 错型（no_std） |

## 依赖面

`Cargo.toml` 的 `[dependencies]` **恰好**两项：`rr3mod`、`rr-hal-api`。
实现 crate（`rr-hal` / `rr-bus` / `rrd`）不得出现；多一件即越界，由
`ci/check.sh` 判红——这就是 ADR-0032 P7 的退出判据“依赖面只指能力面”。

## 目录

```
modules/rr3-sdk/
├── Cargo.toml   # 独立 workspace，路径依赖 ../../base/runtime/sdk/
├── Cargo.lock
├── src/lib.rs   # 只重导出，不立第二份实现
├── ci/check.sh  # 依赖面白名单 + 仓面卫生
└── README.md
```

## 边界

- 不是可部署模块：没有 `module.toml`、没有 `src/main.rs`，不进发布/镜像集合。
- 不复制实现：语义真值仍住 `rr3mod` 与 `rr-hal-api`，本 crate 只做重导出。
