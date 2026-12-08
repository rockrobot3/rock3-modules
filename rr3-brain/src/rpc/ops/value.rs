// SPDX-License-Identifier: Apache-2.0
//! ops 写臂的值域校验（自 `ops.rs` 抽出，判据不变）：组/槽白名单 → 字符串/数值/
//! 秒域/正整数四类域判，返回落 doc 的规范化值；错误文案逐字对位 Python 侧。

use serde_json::{json, Value};

use crate::app::boot::RR3_DIALOG_MAX_UTTERANCE_MS;

use super::{
    rr3_ops_groups_text, rr3_ops_slots_text, rr3_py_float_str, rr3_py_type_name,
    RR3_OPS_STRING_SLOTS, RR3_OPS_WRITE_GROUPS,
};

/// 组/槽白名单校验（组不认/槽不认逐条点名）。
pub(super) fn rr3_ops_slot_check(group: &str, slot: &str) -> Result<(), String> {
    let slots = rr3_ops_slots_of(group)?;
    if !slots.contains(&slot) {
        return Err(format!(
            "组 {group} 槽不认: '{slot}'（白名单 {}）",
            rr3_ops_slots_text(group)
        ));
    }
    Ok(())
}

/// 组白名单取槽名单（组不认点名）。
fn rr3_ops_slots_of(group: &str) -> Result<&'static [&'static str], String> {
    RR3_OPS_WRITE_GROUPS
        .iter()
        .find(|(g, _)| *g == group)
        .map(|(_, slots)| *slots)
        .ok_or_else(|| format!("组不认: '{group}'（白名单 {}）", rr3_ops_groups_text()))
}

/// 类型域值校验（Python 分支同序：字符串槽 → timeout_s → max_utterance_ms），
/// 返回落 doc 的规范化值。
pub(super) fn rr3_ops_value_check(group: &str, slot: &str, value: &Value) -> Result<Value, String> {
    if RR3_OPS_STRING_SLOTS.contains(&slot) {
        return rr3_ops_str(group, slot, value);
    }
    let f = rr3_ops_num(group, slot, value)?;
    rr3_ops_num_slot(group, slot, value, f)
}

/// 数值槽按语义分流：`timeout_s` 走秒域，其余走正整数域。
fn rr3_ops_num_slot(group: &str, slot: &str, value: &Value, f: f64) -> Result<Value, String> {
    if slot == "timeout_s" {
        return rr3_ops_secs(group, slot, f);
    }
    rr3_ops_uint(group, slot, value, f)
}

/// 字符串槽：去空白后非空（B9 自 value_check 按值型拆出）
fn rr3_ops_str(group: &str, slot: &str, value: &Value) -> Result<Value, String> {
    let s = rr3_slot_str(group, slot, value)?;
    if s.is_empty() {
        return Err(format!("槽 {group}.{slot} 不得为空"));
    }
    Ok(json!(s))
}

/// 字符串槽取值（trim 后），非串点名 Python 类型词。
fn rr3_slot_str<'a>(group: &str, slot: &str, value: &'a Value) -> Result<&'a str, String> {
    value.as_str().map(str::trim).ok_or_else(|| {
        format!(
            "槽 {group}.{slot} 须字符串，收到 {}",
            rr3_py_type_name(value)
        )
    })
}

/// 数值前置门：布尔与一切非数值一律拒（Python 侧 bool 是 int 子类，必须显式拦）
fn rr3_ops_num(group: &str, slot: &str, value: &Value) -> Result<f64, String> {
    if value.is_boolean() || !value.is_number() {
        return Err(format!(
            "槽 {group}.{slot} 须数值，收到 {}",
            rr3_py_type_name(value)
        ));
    }
    Ok(value.as_f64().unwrap_or(0.0))
}

/// timeout_s：有限正浮点（NaN 不可比，显式拒，判据"必须 >0"不得让 NaN 漏过）
fn rr3_ops_secs(group: &str, slot: &str, f: f64) -> Result<Value, String> {
    if f.is_nan() || f <= 0.0 {
        return Err(format!(
            "槽 {group}.{slot} 须 >0，收到 {}",
            rr3_py_float_str(f)
        ));
    }
    Ok(json!(f))
}

/// 整数槽（白名单仅 max_utterance_ms）：整值判据 + 正值判据
fn rr3_ops_uint(group: &str, slot: &str, value: &Value, f: f64) -> Result<Value, String> {
    if !rr3_uint_shaped(value, f) {
        return Err(format!(
            "槽 {group}.{slot} 须整数，收到 {}",
            rr3_py_float_str(f)
        ));
    }
    let i = f as i64;
    rr3_pos_int(group, slot, i)?;
    rr3_uint_cap(group, slot, i)?;
    Ok(json!(i))
}

/// 正整数判据（0/负值点名，>0 放行）。
fn rr3_pos_int(group: &str, slot: &str, i: i64) -> Result<(), String> {
    if i > 0 {
        return Ok(());
    }
    Err(format!("槽 {group}.{slot} 须 >0，收到 {i}"))
}

/// 整数槽上界（批789）：写臂与 boot 同一判据（整数槽白名单只有
/// `max_utterance_ms`，超 1min 等于话轮永不封顶）。
fn rr3_uint_cap(group: &str, slot: &str, i: i64) -> Result<(), String> {
    if i > RR3_DIALOG_MAX_UTTERANCE_MS {
        return Err(format!(
            "槽 {group}.{slot} 须 ≤{RR3_DIALOG_MAX_UTTERANCE_MS}，收到 {i}（超上界的话轮永不封顶）"
        ));
    }
    Ok(())
}

/// 整值判据：JSON 整数，或整值浮点（`.0` 尾）。
fn rr3_uint_shaped(value: &Value, f: f64) -> bool {
    value.is_i64() || value.is_u64() || f.fract() == 0.0
}
