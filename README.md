# modules —— rr3-* 模块（生成器落盘十个文件）

每个模块固定由 `rr3-mkmod` 生成下列**十个文件**，缺件不合入
（四类结构角色见 [naming.md](../rock3-docs/docs-rock/process/naming.md) §4，`Cargo.toml` 属"源码"那件的 crate 半边）：

    rock3-modules/rr3-<域>/
    ├── module.toml       ← manifest：身份/能力/事件/资源/健康
    │                        字段字典：rock3-base/runtime/services/rr-registry/src/module.schema.toml
    ├── config.toml       ← 运行参数（改参数不碰源码，环境变量 RR3_ 前缀）
    ├── Cargo.toml        ← 独立 crate（接总线时 path 依赖 rr-ipc / rr-bus）
    ├── src/main.rs       ← 入口骨架（声明六段）
    ├── src/app/mod.rs    ← 应用段：启动装配与会话编排
    ├── src/domain/mod.rs ← 领域段：纯规则与值类型，不含 I/O
    ├── src/ports/mod.rs  ← 端口段：领域依赖的出站接口
    ├── src/adapters/mod.rs ← 适配段：设备/网络/存储的具体实现
    ├── src/rpc/mod.rs    ← 协议段：RPC 请求解析与载荷组装
    └── README.md         ← 能力表 + 事件表 + 配置说明

依赖方向固定：`app → domain`，`adapters` 实现 `ports` 的接口，`rpc` 只做协议面；
反向依赖即评审退回。

**`entry` 字段：在仓相对，装机绝对**。六份 `module.toml` 的 `entry` 写的是**相对**值
（如 `entry = "rr3-sense"`）——它们是**契约工件**，不是注册输入：供 ② 步的
`every_module_manifest_passes_contract` 校验 manifest 形状并钉住模块集合，同时是 `rr3-mkmod`
落盘的产物形态。真正的注册输入是设备上那份：rrd 的注册握手（`rock3-base/runtime/services/rrd/src/conn.rs`）
要求 `manifest.entry` 必须是绝对路径——注册帧带来的 manifest 从线上（wire）来，没有"所在目录"可依据，
相对 `entry` 会被 `AIRY_EINVAL` 拒掉；线级用例
`rrd/tests/register_publish.rs::bad_manifests_name_the_field_and_keep_rrd_alive`
把这条门禁与"文案必须点名绝对路径"钉着。所以：**不要为了让门禁放行而把仓内 `module.toml`
改成绝对路径**（那会把契约工件变成注册输入，等于用仓内夹具去定义生产语义）；绝对 `entry`
由装机环节写入——磁盘装载与打包时的路径改写今天做到哪一步属实况，见
[`rock3-docs/status.md`](../rock3-docs/docs-closed/status.md)。

**目录里有什么**：六个模块位都已建好，六模块全 Rust 同形——rr3-sense / rr3-act /
rr3-interact / rr3-power / rr3-connect / rr3-brain（批N32 件四起 rr3-brain 亦 Rust 化，
与其余模块同形）。模块根目录的文件集合是固定的（2026-11-25 批46 件四一致化）：

| 类别 | 件 | 说明 |
|---|---|---|
| 固定件（六模块全有） | `README.md` · `Cargo.toml` · `Cargo.lock` · `module.toml` · `composite.toml` · `config.toml` · `src/` · `atoms/` | `composite.toml` 是 ⊗ 装配清单；`atoms/<名>/` 为原子件五件套（`atom.toml` + 入口 + `mech.rs` + `assemble.toml` + `private.rs`）——2026-11-27 批87 十七个原子件逐件对表，五件套 17/17 齐全；机制件撞 500 行线时按 `mech.rs` + `mech/<子域>.rs` 拆（`rr3-interact/atoms/face` 是唯一先例，子目录只放机制子域、不放件入口与装配清单） |
| 可选件（按承载形态） | `.cargo/config.toml` · `build.rs` + `sdkconfig.defaults` · `config-<板>.toml` | xtensa 交叉链接配置；espidf 形态构建钩子；装机板变体档（如 rr3-sense 的 `config-esp32.toml`/`config-pi4b.toml`） |

根目录**不放**其它文档与构建现场（espidf 的 `.embuild`/`sdkconfig*` 由仓根
`.gitignore` 统一排除）；每个模块的内构目录见各自 README 与
[`architecture.md`](../rock3-docs/docs-rock/architecture/architecture.md) §3。

**六份 README 同形**（2026-11-27 批73 裁定）：小节固定为 *目录结构 → 总线面 →
心跳自报计数 → 本地自检*，模块专属小节只准插在"总线面"之后（如 interact 的 Web 面板、
brain 的意图规则面）。**没有自报计数的模块也要写这一节**，明说"不上报"与理由——
"这节不存在"与"这模块没有计数"在读者眼里是两件事。测试条数、函数行数这类会漂的数字
一律不抄进模块 README（要写就写"产出者 + 基线号 + 当时值"）。

机器把关：② 步校验六份 `module.toml` 并钉住模块集合，④ 步编译六模块 crate
（rock3-modules/ 下独立工程全量，连同 rock3-tools/、rock3-base/ota 同口径）。

**共享库叶 `rr3-sdk`**（ADR-0032 P7）：`rock3-modules/rr3-sdk/` 是对外 SDK 门面，只重导出
`rr3mod` 与 `rr-hal-api` 两面，依赖面按“只指能力面”钉死。它不是可部署模块——没有
`module.toml` 与 `src/main.rs`，因此不进发布策略/镜像装配集合；发布面判据以
“带 `src/main.rs` 的 crate”为单元口径。
**这些入口今天做到哪一步**（只有自述、还是已接总线）属实况，唯一落点
[`rock3-docs/status.md`](../rock3-docs/docs-closed/status.md)；测试条数只登记在
[`rock3-docs/process/conventions.md`](../rock3-docs/docs-closed/process/conventions.md) §2，本文件都不抄。

生成新模块（CWD 必须是仓库根，默认输出目录是相对的 `rock3-modules/`）：

    cargo run -q --manifest-path rock3-tools/cli/rr3-mkmod/Cargo.toml --bin rr3-mkmod -- rr3-<新域名>

硬规约：模块之间零直连，只经 rr-ipc/rr-bus；依赖写 capabilities 能力名，不写模块名；
主题必须先在 rock3-contracts/messaging/topics.toml 登记，前缀必须等于 manifest.name。
