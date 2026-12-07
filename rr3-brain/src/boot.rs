// SPDX-License-Identifier: Apache-2.0
//! rr3-brain 接入层（批N32 迁移件1 立树，ADR-0017 五层表接入层）。
//!
//! config schema 解析（自 Python composite.py 迁入，ADR-0016 裁定 2.4 键名逐键
//! 对照）：TOML → JSON 文档树（ops/set 写面 live 真值的唯一载体）＋ boot 投影
//! （模型行实效 / cloud timeout / bus call timeout / dialog max_utterance_ms）。
//! 缺段/缺键 fail-closed 点名拒 boot——Python 侧 KeyError 裸奔文案（如 `'cloud'`）
//! 是字典直取的意外产物、非装配观测面设计，Rust 侧按五模块同款中文点名文案承载，
//! 语义（缺即拒、退出交 supervisor）不变。
//!
//! 启动序语义差（批N32 增补裁定 4）：遵 rr3mod bootstrap 固定序（先连总线后读
//! config），Python 侧「config 先于总线连接」的更早 fail-closed 不保留；代价
//! `[rr3-brain.bus].connect_timeout_s` 键随迁移退役（Rust rr3_connect 无该参数
//! 入口，连接等待上界归 rr-bus-api 内部承载），本解析面不再读它。

use std::path::PathBuf;

use serde_json::Value;

/// LLM 模式（对位 cloud/llm.py `LLM_MODE_API`/`LLM_MODE_LOCAL`——常量真值点随
/// 迁移件三归一至 [`crate::cloud`]：解析面按字面 "api"/"local" 承载，鉴权消费面
/// 在 [`crate::cloud::Rr3LlmClient`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rr3LlmMode {
    Api,
    Local,
}

/// LLM 连接行实效（`[[rr3-brain.model]]` 恰一 active 行解析产物，或无表时
/// cloud 段 fallback）。`mode = None` = 随全局档（RR3_BRAIN_CLOUD）——cloud
/// fallback 路径的 Python 同形状。key_ref/mode 的消费面（LLM 客户端鉴权/免鉴权）
/// 在 llm 件 mech [`crate::llm::Rr3LlmHistory`]（客户端在 [`crate::cloud`]）。
#[derive(Debug, Clone)]
pub(crate) struct Rr3ModelRow {
    pub(crate) base_url: String,
    pub(crate) model_id: String,
    pub(crate) key_ref: Option<String>,
    pub(crate) mode: Option<Rr3LlmMode>,
}

/// cloud 段四键实效（asr/llm/tts 三客户端装配与 ops/set 写后重建共用的取数口——
/// Python composite 读 `cloud_cfg` 字典同形状：live 写后重建读 doc 新值，重启回
/// config.toml 真值）。
#[derive(Debug, Clone)]
pub(crate) struct Rr3CloudCfg {
    pub(crate) base_url: String,
    pub(crate) asr_model: String,
    pub(crate) tts_model: String,
    pub(crate) timeout_s: f64,
}

/// cloud 段四键读取（boot 校验保证在册，缺失时 Err 点名——fail-closed 不静默）。
pub(crate) fn rr3_cloud_cfg_of(doc: &Value) -> Result<Rr3CloudCfg, String> {
    let cloud = rr3_brain_sect(doc, "cloud")?;
    Ok(Rr3CloudCfg {
        base_url: rr3_req_str(cloud, "cloud", "base_url")?.to_string(),
        asr_model: rr3_req_str(cloud, "cloud", "asr_model")?.to_string(),
        tts_model: rr3_req_str(cloud, "cloud", "tts_model")?.to_string(),
        timeout_s: rr3_req_f64(cloud, "cloud", "timeout_s")?,
    })
}

/// 本模块 config 形状：JSON 文档树（ops/set 写面 live 真值）＋ boot 投影。
/// 投影是 boot 时的解析快照——ops/list llm 组回显源（model）刻意**不随 live 写
/// 回填**（Python composite base_url/model_id boot 局部变量同形状，B-14① 双源
/// 分裂不在本单修，重启回新值）；doc 是 ops/set 的唯一写面。
#[derive(Debug, Clone)]
pub(crate) struct Rr3BrainCfg {
    pub(crate) doc: Value,
    pub(crate) model: Rr3ModelRow,
    pub(crate) cloud_timeout_s: f64,
    pub(crate) call_timeout_s: f64,
    pub(crate) max_utterance_ms: i64,
    /// 唤醒词门控（`[rr3-brain.wake]` 可选段；缺段 = 关闭，行为与旧版逐点等价）
    pub(crate) wake: Rr3WakeCfg,
    /// config 文件路径（面板模型行落盘写面消费，ADR-0023）：解析器是纯函数不碰
    /// 路径解析，`main` 装配段用 `rr3mod::rr3_config_path` 投影后注入。
    /// `None` = 未注入（测试直造 cfg），落盘写面 fail-closed 拒写。
    pub(crate) config_path: Option<PathBuf>,
}

/// 总线 RPC 超时缺省（B-13①：`[rr3-brain.bus].call_timeout_s` 缺键时的回落值——
/// 对位 composite.py `RR3_BUS_CALL_TIMEOUT_DEFAULT_S`，真值点 = config.toml 注释）
pub(crate) const RR3_BUS_CALL_TIMEOUT_DEFAULT_S: f64 = 30.0;

/// 超时类配置的合理上界（秒）：语音链路里超过 1h 的超时等同挂死；同时保证
/// `Duration::from_secs_f64` 不会因 NaN/负数/超 u64 范围在运行期 panic。
const RR3_CFG_TIMEOUT_MAX_S: f64 = 3600.0;

/// dialog 话轮封顶缺省（`[rr3-brain.dialog].max_utterance_ms` 缺键回落；
/// 对位 composite.py `dialog_cfg.get("max_utterance_ms", 8000)`）
pub(crate) const RR3_DIALOG_MAX_UTTERANCE_DEFAULT_MS: i64 = 8000;
/// dialog 话轮封顶上界（ms，批789）：封顶是"一句话最多说多久"的活性判据——
/// 超过一分钟的封顶在生产等于永不过期（状态机等不到收尾，话轮挂死），与
/// 同一判据注释里"永不过期是误配"的另一半对齐；boot 与 ops/set 写臂共用。
pub(crate) const RR3_DIALOG_MAX_UTTERANCE_MS: i64 = 60_000;

mod model;
mod wake;
pub(crate) use model::{rr3_base_url_check, rr3_brain_model_row};
pub(crate) use wake::Rr3WakeCfg;
use wake::*;

// ---------- 文档树下钻助手（点名文案与 power/sense 同款中文形状） ----------

/// 取 `[rr3-brain.<sect>]` 段（缺段点名拒）。
pub(super) fn rr3_brain_sect<'a>(doc: &'a Value, sect: &str) -> Result<&'a Value, String> {
    doc.get("rr3-brain")
        .and_then(|b| b.get(sect))
        .ok_or_else(|| format!("config 缺 [rr3-brain.{sect}] 段"))
}

/// 段内字符串键（缺键/非串点名拒）。
pub(super) fn rr3_req_str<'a>(
    sect: &'a Value,
    sect_name: &str,
    key: &str,
) -> Result<&'a str, String> {
    sect.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("config [rr3-brain.{sect_name}] 缺 {key}（字符串）"))
}

/// 段内超时类数值键（缺键/非数/非有限/非正/超上界一律点名拒）：这些值最终
/// 进 `Duration::from_secs_f64`，NaN/负数/超 u64 范围会在运行期 panic，配置面
/// 必须先把它们挡在启动路径外。
fn rr3_req_f64(sect: &Value, sect_name: &str, key: &str) -> Result<f64, String> {
    let v = sect
        .get(key)
        .ok_or_else(|| format!("config [rr3-brain.{sect_name}] 缺 {key}（数值）"))?;
    rr3_timeout_value(v, sect_name, key)
}

/// 超时值域校验（已取到的 `Value`）：有限、>0、≤ 上界。
fn rr3_timeout_value(v: &Value, sect_name: &str, key: &str) -> Result<f64, String> {
    let x = v
        .as_f64()
        .ok_or_else(|| format!("config [rr3-brain.{sect_name}] {key} 须数值"))?;
    rr3_timeout_cap(x, sect_name, key)?;
    Ok(x)
}

/// 超时上界（有限、>0、≤ 上界）。
fn rr3_timeout_cap(x: f64, sect_name: &str, key: &str) -> Result<(), String> {
    if !x.is_finite() || x <= 0.0 || x > RR3_CFG_TIMEOUT_MAX_S {
        return Err(format!(
            "config [rr3-brain.{sect_name}] {key} 须为 (0, {RR3_CFG_TIMEOUT_MAX_S}] 秒内的有限数，收到 {x}"
        ));
    }
    Ok(())
}

/// Python float 的打印形状（config 就绪行逐字对位）：整值补 .0（20 → "20.0"），
/// 小数走最短往返（17.25 → "17.25"）。
pub(crate) fn rr3_py_float_repr(x: f64) -> String {
    if x.fract() == 0.0 && x.is_finite() {
        format!("{x:.1}")
    } else {
        format!("{x}")
    }
}

/// TOML 文本 → Rr3BrainCfg。文档树整体进 [`Rr3BrainCfg::doc`]（ops/set 写面），
/// boot 投影当场解析——缺段/缺键/类型不合法一律 Err 拒 boot（fail-closed）。
pub(crate) fn rr3_brain_cfg_parse(text: &str) -> Result<Rr3BrainCfg, String> {
    let doc: Value = toml::from_str(text).map_err(|e| format!("config TOML 解析失败: {e}"))?;
    let cloud_timeout_s = rr3_cloud_check(&doc)?;
    let (model, call_timeout_s, max_utterance_ms, wake) = rr3_cfg_proj(&doc)?;
    Ok(Rr3BrainCfg {
        doc,
        model,
        cloud_timeout_s,
        call_timeout_s,
        max_utterance_ms,
        wake,
        config_path: None,
    })
}

/// boot 投影：模型行实效 + bus/dialog/wake 三段（cloud 段由 [`rr3_cloud_check`] 核）。
fn rr3_cfg_proj(doc: &Value) -> Result<(Rr3ModelRow, f64, i64, Rr3WakeCfg), String> {
    // 模型行实效（fail-closed 同 boot：active 数≠1 等在连接注册之后仍拒不放行）
    let model = rr3_brain_model_row(doc)?;
    // bus 段可选（Python cfg["rr3-brain"].get("bus", {}) 同形状）；
    // connect_timeout_s 已随迁移退役（批N32 增补裁定 4），本面不读
    let call_timeout_s = rr3_bus_timeout_of(doc)?;
    // dialog 段必填（Python dialog_cfg = cfg["rr3-brain"]["dialog"] 直取同义），
    // 键可选缺省 8000；<=0 与 ops/set 写臂同一判据拒（起轮即过期/永不过期都是误配）
    let max_utterance_ms = rr3_dialog_ms_of(doc)?;
    // 唤醒词段可选（缺段 = 关闭门控；见 [`rr3_wake_cfg_of`]）
    let wake = rr3_wake_cfg_of(doc)?;
    Ok((model, call_timeout_s, max_utterance_ms, wake))
}

/// cloud 段必填四键 + timeout_s（Python cfg["rr3-brain"]["cloud"] 直取同义；
/// llm_model 只在无模型行表的 fallback 路径消费，由 rr3_brain_model_row 点名）。
fn rr3_cloud_check(doc: &Value) -> Result<f64, String> {
    let cloud = rr3_brain_sect(doc, "cloud")?;
    rr3_req_str(cloud, "cloud", "base_url")?;
    rr3_req_str(cloud, "cloud", "asr_model")?;
    rr3_req_str(cloud, "cloud", "tts_model")?;
    rr3_req_f64(cloud, "cloud", "timeout_s")
}

/// `[rr3-brain.bus]` 段（可选段）：`call_timeout_s` 缺段/缺键一律回落总线缺省，
/// 在册即按超时值域核（非有限/≤0/超上界点名拒）。
fn rr3_bus_timeout_of(doc: &Value) -> Result<f64, String> {
    let Some(bus) = rr3_bus_sect(doc) else {
        return Ok(RR3_BUS_CALL_TIMEOUT_DEFAULT_S);
    };
    match bus.get("call_timeout_s") {
        Some(v) => rr3_timeout_value(v, "bus", "call_timeout_s"),
        None => Ok(RR3_BUS_CALL_TIMEOUT_DEFAULT_S),
    }
}

/// `[rr3-brain.bus]` 段（可选段）。
fn rr3_bus_sect(doc: &Value) -> Option<&Value> {
    doc.get("rr3-brain").and_then(|b| b.get("bus"))
}

/// `[rr3-brain.dialog]` 段（必填段）：`max_utterance_ms` 缺键回落缺省，在册即
/// 整数且 >0（<=0 与 ops/set 写臂同判据）。
fn rr3_dialog_ms_of(doc: &Value) -> Result<i64, String> {
    let dialog = rr3_brain_sect(doc, "dialog")?;
    let Some(v) = dialog.get("max_utterance_ms") else {
        return Ok(RR3_DIALOG_MAX_UTTERANCE_DEFAULT_MS);
    };
    let n = v
        .as_i64()
        .ok_or("config [rr3-brain.dialog] max_utterance_ms 须整数")?;
    if n <= 0 {
        return Err(format!(
            "config [rr3-brain.dialog] max_utterance_ms 须 >0，收到 {n}"
        ));
    }
    rr3_dialog_cap(n)?;
    Ok(n)
}

/// 话轮封顶上界：超 1min 等于永不过期（话轮挂死），按配置错拒 boot。
fn rr3_dialog_cap(n: i64) -> Result<(), String> {
    if n > RR3_DIALOG_MAX_UTTERANCE_MS {
        return Err(format!(
            "config [rr3-brain.dialog] max_utterance_ms 须 ≤{RR3_DIALOG_MAX_UTTERANCE_MS}，收到 {n}（超上界的话轮永不封顶）"
        ));
    }
    Ok(())
}

/// config 路径投影（ADR-0023 模型行落盘用）：与 [`rr3mod::bootstrap`] 实读同一
/// 解析单点 [`rr3mod::rr3_config_path`]——解析器本身是纯函数不碰路径，装配段把
/// 此处结果注入 [`Rr3BrainCfg::config_path`]，面板写面才能落回同一份文件。
pub(crate) fn rr3_brain_cfg_path(config_env: Option<&'static str>) -> Result<PathBuf, String> {
    let manifest_path = std::env::var(rr3mod::RR3_MANIFEST_ENV).map_err(|_| {
        format!(
            "缺环境变量 {}（rrd spawn 注入；bootstrap 同源）",
            rr3mod::RR3_MANIFEST_ENV
        )
    })?;
    Ok(PathBuf::from(rr3mod::rr3_config_path(
        config_env,
        &manifest_path,
    )))
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use fixtures::*;
