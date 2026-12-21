# modules —— rr3-* 模块（六个可部署模块 + 共享库叶 rr3-sdk）

`rr3-mkmod` 落盘的是**骨架**（结构角色见 [naming.md](../rock3-docs/docs-rock/process/naming.md) §4），
各模块按当前五层目录（`src/` 下接入 `app`、领域 `domain`、端口 `ports`、适配 `adapters`，
协议面 `rpc.rs` 或 `rpc/` 子目录）演进，缺件不合入：

    rock3-modules/rr3-<域>/
    ├── module.toml       ← manifest：身份/能力/事件/RPC/资源/健康
    │                        字段字典：rock3-base/runtime/services/rr-registry/src/module.schema.toml
    ├── composite.toml    ← ⊗ 组合件装配清单（atoms + handles/ops/no_injection）
    ├── config.toml       ← 运行参数（改参数不碰源码，环境变量 RR3_ 前缀）
    ├── Cargo.toml        ← 独立 crate（独立 workspace，path 依赖 rr-ipc / rr-bus / rr-hal / rr3mod）
    ├── atoms/<名>/       ← 原子件五件套：atom.toml + 入口 + mech.rs + assemble.toml + private.rs
    │                        （机制撞 400/500 行线时按 mech.rs + mech/<子域>.rs 拆）
    ├── src/main.rs       ← 入口：装配与启动（薄）
    ├── src/app/          ← 应用段：boot 接入（config 解析/探活/装配）+ dispatch 机制注册面
    ├── src/domain/       ← 领域段：纯规则与值类型，不含 I/O
    ├── src/ports/        ← 端口段：领域依赖的出站接口
    ├── src/adapters/     ← 适配段：设备/网络/存储/云端的具体实现
    ├── src/rpc.rs（或 rpc/）← 协议段：RPC 请求解析与载荷组装
    └── README.md         ← 目录结构 + 总线面 + 计数 + 本地自检
    （可选件：.cargo/config.toml · build.rs + sdkconfig.defaults · config-<板>.toml）

依赖方向固定：`app → domain`，`adapters` 实现 `ports` 的接口，`rpc` 只做协议面；
模块之间零直连，只经 rr-ipc/rr-bus；反向依赖即评审退回。`config.toml` 的每个键
都必须有生产源码字面读者（CI 门 ⑨-ac 执法），策略量经 config 数据化注入。

**`entry` 字段：在仓相对，装机绝对**。六份 `module.toml` 的 `entry` 写的是**相对**值
（如 `entry = "rr3-sense"`）——它们是**契约工件**，不是注册输入：供 ② 步的
`every_module_manifest_passes_contract` 校验 manifest 形状并钉住模块集合。真正的注册
输入是设备上那份：rrd 注册握手（`rock3-base/runtime/services/rrd/src/conn.rs`）要求
`manifest.entry` 必须是绝对路径，相对 `entry` 会被 `AIRY_EINVAL` 拒掉；绝对 `entry`
由装机环节写入（实况见 [`rock3-docs/status.md`](../rock3-docs/docs-closed/status.md)）。

**目录里有什么**：六个可部署模块位齐全，六模块全 Rust 同形——rr3-sense / rr3-act /
rr3-interact / rr3-power / rr3-connect / rr3-brain。模块根目录文件集合固定：
`README.md` · `Cargo.toml` · `Cargo.lock` · `module.toml` · `composite.toml` ·
`config.toml` · `src/` · `atoms/`（`atoms/<名>/` 为原子件五件套，`rr3-interact/atoms/face`
的 `mech/<子域>.rs` 是机制拆分先例）。根目录不放其它文档与构建现场（espidf 的
`.embuild`/`sdkconfig*` 由仓根 `.gitignore` 排除）；内构目录见各模块 README 与
[`architecture.md`](../rock3-docs/docs-rock/architecture/architecture.md) §3。

**六份 README 同形**（2026-11-27 批73 裁定）：小节固定为 *目录结构 → 总线面 →
心跳自报计数 → 本地自检*，模块专属小节只准插在"总线面"之后（如 interact 的 Web 面板、
brain 的意图规则面）。**没有自报计数的模块也要写这一节**，明说"不上报"与理由。
测试条数、函数行数这类会漂的数字一律不抄进模块 README。

机器把关：② 步校验六份 `module.toml` 并钉住模块集合，④ 步编译六模块 crate
（`rock3-modules/` 下独立工程全量，连同 `rock3-tools/`、`rock3-base/ota` 同口径）。

**共享库叶 `rr3-sdk`**（ADR-0032 P7）：`rock3-modules/rr3-sdk/` 是对外 SDK 门面，只重导出
`rr3mod` 与 `rr-hal-api` 两面，依赖面按“只指能力面”钉死。它不是可部署模块——没有
`module.toml` 与 `src/main.rs`，因此不进发布策略/镜像装配集合；发布面判据以
“带 `src/main.rs` 的 crate”为单元口径。其独立门禁在伞仓 `ci/leaves/rr3-sdk.sh`。
**这些入口今天做到哪一步**（只有自述、还是已接总线）属实况，唯一落点
[`rock3-docs/status.md`](../rock3-docs/docs-closed/status.md)；测试条数只登记在
[`rock3-docs/process/conventions.md`](../rock3-docs/docs-closed/process/conventions.md) §2。

生成新模块（CWD 必须是仓库根，默认输出目录是相对的 `rock3-modules/`）：

    cargo run -q --manifest-path rock3-tools/cli/rr3-mkmod/Cargo.toml --bin rr3-mkmod -- rr3-<新域名>

硬规约：模块之间零直连，只经 rr-ipc/rr-bus；依赖写 capabilities 能力名，不写模块名；
主题必须先在 rock3-contracts/messaging/topics.toml 登记，前缀必须等于 manifest.name。
安全阈值跨模块不复制硬编码：rr3-power 的 `[rr3-power.battery]` 是低电阈值/周期单一真值，
rr3-act 与 rr3-sense 经各自 config 注入并由防漂移单测钉住（见各模块 README）。
