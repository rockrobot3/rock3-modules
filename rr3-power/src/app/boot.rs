// SPDX-License-Identifier: Apache-2.0
//! rr3-power 接入层（0.0.8 W-A 批1 拆分，ADR-0017 五层表接入层）。
//!
//! config schema 解析（自原 composite.rs 迁入：TOML 下钻、缺字段点名、周期钳制
//! 留痕——文案是装配观测面，逐字不变）＋ HAL 电源面/轨压面选择与开机探活编排
//! （Unsupported 即 Err 上抛：能力缺失显式回错，不静默带病常驻）＋两行就绪回显。
//! 本层零业务 match——策略量经 config 数据化注入（阈值/周期），rail 阈值倒挂
//! 执法是解析面策略合法性，不是业务分支。

use rr_hal::backend::{rr3_backend_resolve, rr3_hal_power, rr3_hal_rail, RR3_BACKEND_PLACEHOLDER};
use rr_hal_api::{Rr3BatteryState, Rr3Power, Rr3Rail};

use crate::battery::Rr3BatteryCfg;
use crate::charger::Rr3ChargerCfg;
use crate::domain::config::{Rr3PowerCfg, Rr3RailCfg};

/// HAL 电源面选择 + 开机探活：首读即探活（Unsupported / 读数失败显式回错），
/// 「电源面就绪」回显归本编排（方案 §4.1 映射表字面）。返回三元——句柄半、
/// 后端名（"电池读数失败（{backend}）"文案复用）、首读（Dispatcher.last 种子）。
pub(crate) fn rr3_power_probe() -> Result<(Box<dyn Rr3Power>, &'static str, Rr3BatteryState), String>
{
    let (dev, backend) = rr3_hal_power();
    let first = dev
        .battery()
        .map_err(|e| format!("电源面探活失败({backend}): {e}"))?;
    eprintln!(
        "电源面就绪: {backend} 电量 {}% {}mV charging={}",
        first.percent, first.voltage_mv, first.charging
    );
    Ok((dev, backend, first))
}

/// HAL 轨压面选择 + 开机探活（批N2 件五）：`rail.up = true` 时能力缺失显式回错，
/// 不静默带病常驻（与电源面同一 fail-closed 口径；今日全后端占位，宿主真件归
/// 0.0.7 敞口 12 行——up=false 是 host 档合法不适用，无测点不探活）。
pub(crate) fn rr3_rail_probe(cfg: &Rr3RailCfg) -> Result<(Box<dyn Rr3Rail>, &'static str), String> {
    let (rail_dev, rail_backend) = rr3_hal_rail();
    if cfg.up {
        rr3_rail_touch(rail_dev.as_ref(), rail_backend, &cfg.domain)?;
    }
    Ok((rail_dev, rail_backend))
}

/// 轨压面首读探活 + 就绪回显（up=false 是合法不适用，不探活）。
fn rr3_rail_touch(dev: &dyn Rr3Rail, backend: &str, domain: &str) -> Result<(), String> {
    dev.rr3_read(domain)
        .map_err(|e| format!("轨压面探活失败({backend}): {e}"))?;
    eprintln!("轨压面就绪: {backend} domain={domain}");
    Ok(())
}

/// 两面探活 + 分发器构造：探活次序与就绪回显逐字不变，任一探活失败即致命。
pub(crate) fn rr3_power_ready(
    cfg: Rr3PowerCfg,
) -> Result<crate::app::dispatch::Rr3PowerDispatcher, String> {
    let (dev, backend, first) = rr3_power_probe()?;
    let (rail_dev, rail_backend) = rr3_rail_probe(&cfg.rail)?;
    // 面选择摘要（可定位一行）：全局 hal 档 + 电源/轨压两面后端 + 轨压面是否启用
    eprintln!(
        "面选择: hal={} battery={backend} rail={rail_backend} rail_up={}",
        rr3_backend_resolve().unwrap_or(RR3_BACKEND_PLACEHOLDER),
        cfg.rail.up
    );
    Ok(crate::app::dispatch::Rr3PowerDispatcher::new(
        dev,
        backend,
        rail_dev,
        rail_backend,
        cfg,
        first,
    ))
}

/// 采样周期下限（ms）：0/极小值若折 1ms，会变成 I2C/轨压读数自旋，把 CPU 与
/// 总线占满；100ms 是"读数够新"与"不自旋"的折中（生产最低档 rail=1000ms）。
const RR3_MIN_PERIOD_MS: u64 = 100;
/// 采样周期上界（ms）：低电保护与轨压判定都靠采样新鲜度，超过一小时的"周期
/// 采样"与停更不可区分；且三处 `now + Duration::from_millis(period)`（battery/
/// charger/rail 拍）在超大配置下会溢出 `Instant`，panic 落在 on_tick 里会把
/// 整模块判死重启。越界按配置错拒 boot，不钳位——静默改意图比拒绝更难查。
const RR3_MAX_PERIOD_MS: u64 = 3_600_000;

/// TOML 文本 → Rr3PowerCfg。手工下钻不引 serde derive：字段个位数，
/// 点名缺字段的文案比派生宏的默认报错可读（rr3-act 同款）。
pub(crate) fn rr3_power_cfg_parse(text: &str) -> Result<Rr3PowerCfg, String> {
    let v: toml::Value = toml::from_str(text).map_err(|e| format!("config TOML 解析失败: {e}"))?;
    rr3_power_sects(&v)
}

/// battery/charger/rail 三段（既有红例的次序契约：battery → charger → rail）。
fn rr3_power_sects(v: &toml::Value) -> Result<Rr3PowerCfg, String> {
    // rail 段（批N2 件五）殿后——段必填＋全键必填，up=false 惰性但显式写
    Ok(Rr3PowerCfg {
        battery: rr3_power_battery(v)?,
        charger: rr3_power_charger(v)?,
        rail: rr3_power_rail(v)?,
    })
}

/// `[rr3-power.<名>]` 段取址（缺段点名）。
fn rr3_power_sect(v: &toml::Value, name: &str) -> Result<toml::Value, String> {
    v.get("rr3-power")
        .and_then(|s| s.get(name))
        .cloned()
        .ok_or_else(|| format!("config 缺 [rr3-power.{name}] 段"))
}

/// battery 段取址 + 解析 + 阈值次序（ADR-0027 裁定 1）。
fn rr3_power_battery(v: &toml::Value) -> Result<Rr3BatteryCfg, String> {
    let cfg = rr3_battery_of(&rr3_power_sect(v, "battery")?)?;
    rr3_battery_order(&cfg)?;
    Ok(cfg)
}

/// 阈值次序：关断线必须严格低于禁动线（ADR-0027 裁定 1）。
///
/// 相等或倒挂时，关断请求可能在"尚未进入低电段"的状态下成立——相序前提
/// （先禁动、后切轨）就不再有保证。这条是装载门判据：配置错就拒 boot，
/// 不靠运行期"碰巧没触发"。
fn rr3_battery_order(cfg: &Rr3BatteryCfg) -> Result<(), String> {
    if cfg.cutoff_voltage_mv >= cfg.low_voltage_mv {
        return Err(format!(
            "config [rr3-power.battery] 阈值倒挂: cutoff={}mV 必须 < low={}mV（关断线不得高于禁动线，ADR-0027 裁定 1）",
            cfg.cutoff_voltage_mv, cfg.low_voltage_mv
        ));
    }
    Ok(())
}

/// charger 段取址 + 解析。
fn rr3_power_charger(v: &toml::Value) -> Result<Rr3ChargerCfg, String> {
    rr3_charger_of(&rr3_power_sect(v, "charger")?)
}

/// rail 段取址 + 解析。
fn rr3_power_rail(v: &toml::Value) -> Result<Rr3RailCfg, String> {
    rr3_rail_of(&rr3_power_sect(v, "rail")?)
}

/// `[rr3-power.battery]` 段：三键全必填（周期低于下限钳制留痕）。
fn rr3_battery_of(sect: &toml::Value) -> Result<Rr3BatteryCfg, String> {
    Ok(Rr3BatteryCfg {
        sample_period_ms: rr3_period(sect, "sample_period_ms", "battery")?,
        low_voltage_mv: rr3_u16(sect, "low_voltage_mv", "battery")?,
        cutoff_voltage_mv: rr3_u16(sect, "cutoff_voltage_mv", "battery")?,
    })
}

/// `[rr3-power.charger]` 段：周期必填。
fn rr3_charger_of(sect: &toml::Value) -> Result<Rr3ChargerCfg, String> {
    Ok(Rr3ChargerCfg {
        state_period_ms: rr3_period(sect, "state_period_ms", "charger")?,
    })
}

/// `[rr3-power.rail]` 段：全键必填 + 阈值次序（severe < mild，相等则 Mild 档
/// 不可达，属误配不是"更保守"）。
fn rr3_rail_of(sect: &toml::Value) -> Result<Rr3RailCfg, String> {
    let rail = rr3_rail_fields(sect)?;
    rr3_rail_order(&rail)?;
    Ok(rail)
}

/// 阈值次序（severe < mild，相等则 Mild 档不可达，属误配不是"更保守"）。
fn rr3_rail_order(rail: &Rr3RailCfg) -> Result<(), String> {
    if rail.severe_mv >= rail.mild_mv {
        return Err(format!(
            "config [rr3-power.rail] 阈值倒挂: severe={}mV 必须 < mild={}mV（相等则 Mild 档不可达）",
            rail.severe_mv, rail.mild_mv
        ));
    }
    Ok(())
}

/// rail 段全键取值（缺键/类型错逐键点名）。
fn rr3_rail_fields(sect: &toml::Value) -> Result<Rr3RailCfg, String> {
    Ok(Rr3RailCfg {
        up: rr3_rail_up(sect)?,
        domain: rr3_rail_domain(sect)?,
        sample_period_ms: rr3_period(sect, "sample_period_ms", "rail")?,
        mild_mv: rr3_u16(sect, "mild_mv", "rail")?,
        severe_mv: rr3_u16(sect, "severe_mv", "rail")?,
        max_age_ms: rr3_u32(sect, "max_age_ms", "rail")?,
    })
}

/// `up`：必填布尔（缺键报"缺"，键在非布尔带原值点名——批809）。
fn rr3_rail_up(sect: &toml::Value) -> Result<bool, String> {
    let Some(v) = sect.get("up") else {
        return Err("config [rr3-power.rail] 缺 up（布尔）".to_string());
    };
    v.as_bool()
        .ok_or_else(|| format!("config [rr3-power.rail] up 须布尔，收到 {v}"))
}

/// `domain`：必填非空字符串（缺键报"缺"，键在非法带原值点名——批809）。
fn rr3_rail_domain(sect: &toml::Value) -> Result<String, String> {
    let Some(v) = sect.get("domain") else {
        return Err("config [rr3-power.rail] 缺 domain（非空字符串）".to_string());
    };
    v.as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("config [rr3-power.rail] domain 须非空字符串，收到 {v}"))
}

/// `[rr3-power.<段>] <key>` 取 u16（0..=65535 整数；缺键报"缺"，键在但非法
/// 带原值点名——批808：键在却报"缺"会把排障引向错方向）。
fn rr3_u16(sect: &toml::Value, key: &str, sect_name: &str) -> Result<u16, String> {
    let Some(v) = sect.get(key) else {
        return Err(format!(
            "config [rr3-power.{sect_name}] 缺 {key}（0–65535 整数）"
        ));
    };
    v.as_integer()
        .filter(|n| *n >= 0 && *n <= u16::MAX as i64)
        .map(|n| n as u16)
        .ok_or_else(|| format!("config [rr3-power.{sect_name}] {key} 须为 0–65535 整数，收到 {v}"))
}

/// 取 u32（0..=u32::MAX 整数）。
fn rr3_u32(sect: &toml::Value, key: &str, sect_name: &str) -> Result<u32, String> {
    let Some(v) = sect.get(key) else {
        return Err(format!(
            "config [rr3-power.{sect_name}] 缺 {key}（0–4294967295 整数）"
        ));
    };
    v.as_integer()
        .filter(|n| *n >= 0 && *n <= u32::MAX as i64)
        .map(|n| n as u32)
        .ok_or_else(|| {
            format!("config [rr3-power.{sect_name}] {key} 须为 0–4294967295 整数，收到 {v}")
        })
}

/// 取 u64（非负整数）。
fn rr3_u64(sect: &toml::Value, key: &str, sect_name: &str) -> Result<u64, String> {
    let Some(v) = sect.get(key) else {
        return Err(format!(
            "config [rr3-power.{sect_name}] 缺 {key}（非负整数）"
        ));
    };
    v.as_integer()
        .filter(|n| *n >= 0)
        .map(|n| n as u64)
        .ok_or_else(|| format!("config [rr3-power.{sect_name}] {key} 须为非负整数，收到 {v}"))
}

/// 周期键双界（批785 补上界）：低于下限折 [`RR3_MIN_PERIOD_MS`] 并打一行
/// （哪个键、原值、钳后值）；越 [`RR3_MAX_PERIOD_MS`] 直接拒 boot（保护面
/// 停更 + `Instant` 溢出都是配置错，钳位会掩盖写错的意图）。
fn rr3_period(sect: &toml::Value, key: &str, sect_name: &str) -> Result<u64, String> {
    let raw = rr3_u64(sect, key, sect_name)?;
    rr3_period_cap(key, sect_name, raw)?;
    Ok(rr3_period_floor(key, sect_name, raw))
}

/// 周期上界门：键名与所在段进文案，越界即拒（不钳）。
fn rr3_period_cap(key: &str, sect_name: &str, raw: u64) -> Result<(), String> {
    if raw > RR3_MAX_PERIOD_MS {
        return Err(format!(
            "config [rr3-power.{sect_name}] {key} 须在 {RR3_MIN_PERIOD_MS}..={RR3_MAX_PERIOD_MS}ms，收到 {raw}（超上界会让保护面停更并溢出 Instant）"
        ));
    }
    Ok(())
}

/// 周期下限钳制留痕（低于下限折 [`RR3_MIN_PERIOD_MS`] 并点名原值/钳后值）。
fn rr3_period_floor(key: &str, sect_name: &str, raw: u64) -> u64 {
    if raw < RR3_MIN_PERIOD_MS {
        eprintln!(
            "config [rr3-power.{sect_name}] {key}={raw} 低于采样下限，钳到 {RR3_MIN_PERIOD_MS}ms（防读数自旋）"
        );
        return RR3_MIN_PERIOD_MS;
    }
    raw
}

/// 启动自述：模块名/版本行 + 电源面两原子件的 SURFACE 行（装配层调用）。
pub(crate) fn rr3_power_banner() {
    use crate::{battery, charger};
    eprintln!("rr3-power {} (0.0.2 T4b 实装)", rr_ipc::rr3_build_version());
    for line in battery::SURFACE
        .iter()
        .copied()
        .chain(charger::SURFACE.iter().copied())
    {
        eprintln!("  {line}");
    }
}

/// config/rail 两行回显（cutoff「声明未生效」文案逐字红线；批802 点名实际读的
/// config 文件——env 覆盖与 manifest 同目录两个来源在启动行即可区分）。
pub(crate) fn rr3_power_echo(cfg: &Rr3PowerCfg, cfg_path: &str) {
    eprintln!(
        "config 就绪（{cfg_path}）: battery sample={}ms low={}mV charger state={}ms | cutoff={}mV（声明未生效：本版不关断，归 M6）",
        cfg.battery.sample_period_ms,
        cfg.battery.low_voltage_mv,
        cfg.charger.state_period_ms,
        cfg.battery.cutoff_voltage_mv,
    );
    if cfg.rail.up {
        eprintln!(
            "rail 监测就绪: domain={} mild={}mV severe={}mV max_age={}ms period={}ms",
            cfg.rail.domain,
            cfg.rail.mild_mv,
            cfg.rail.severe_mv,
            cfg.rail.max_age_ms,
            cfg.rail.sample_period_ms
        );
    } else {
        eprintln!("rail 未启用（up=false，合法不适用显式写）");
    }
}

#[cfg(test)]
mod tests;
