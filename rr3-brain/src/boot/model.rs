// SPDX-License-Identifier: Apache-2.0
//! 模型行解析与 base_url 裁决（`[[rr3-brain.model]]` 恰一 active 行；
//! 无表时 cloud 段 fallback 四元组）。自 `boot.rs` 按职责抽出，外部路径经
//! 门面再导出保持不变。

use serde_json::Value;

use super::{rr3_brain_sect, rr3_req_str, Rr3LlmMode, Rr3ModelRow};

/// 模型行 `base_url` 语义（ADR-0023）：**完整 OpenAI 兼容 API 根**（含版本段），
/// 客户端只追加 `/chat/completions`。各厂商版本段各写各的——DeepSeek
/// `https://api.deepseek.com/v1`、GLM `https://open.bigmodel.cn/api/paas/v4`、
/// Qwen `https://dashscope.aliyuncs.com/compatible-mode/v1`——**不按主机名猜**，
/// 否则就是换了个方式的厂商绑定。
///
/// cloud 段 fallback 路径的 `cloud.base_url` 是主机根（ASR/TTS 的
/// `{base}/v1/audio/*` 同源消费），此处补成完整根：路径为空补 `/v1`，已有路径原样。
pub(super) fn rr3_model_api_root(host_or_root: &str) -> String {
    let s = host_or_root.trim().trim_end_matches('/');
    if s.is_empty() {
        return String::new();
    }
    let has_path = rr3_root_has_path(s);
    if has_path {
        s.to_string()
    } else {
        format!("{s}/v1")
    }
}

/// 根串是否已含路径（`scheme://host` 后的首字符 `/` 之外也算路径段）。
fn rr3_root_has_path(s: &str) -> bool {
    match s.split_once("://") {
        Some((_, rest)) => rest.contains('/'),
        None => s.contains('/'),
    }
}

/// 模型行 `base_url` 取值裁决（boot 解析与面板写面共用一档）：非空、
/// `http(s)://` 开头、不得含 `/chat/completions`（客户端自拼，防双拼 404）。
pub(crate) fn rr3_base_url_check(base_url: &str) -> Result<(), String> {
    if base_url.is_empty() {
        return Err("base_url 不得为空".to_string());
    }
    rr3_base_url_scheme(base_url)?;
    rr3_base_url_tail(base_url)
}

/// 协议头判定：须为 `http(s)://` 完整 API 根。
fn rr3_base_url_scheme(base_url: &str) -> Result<(), String> {
    if base_url.starts_with("http://") || base_url.starts_with("https://") {
        return Ok(());
    }
    Err(format!(
        "base_url 须为完整 API 根（http:// 或 https:// 开头）: {base_url}"
    ))
}

/// 尾段判定：不得含 `/chat/completions`（客户端自拼，防双拼 404）。
fn rr3_base_url_tail(base_url: &str) -> Result<(), String> {
    if !base_url
        .trim_end_matches('/')
        .ends_with("/chat/completions")
    {
        return Ok(());
    }
    Err(format!(
        "base_url 是完整 API 根，不得含 /chat/completions（客户端自拼）: {base_url}"
    ))
}

/// LLM 连接行解析（自 composite.py `rr3_brain_model_row` 逐语义迁入，0.0.6 抽象批）：
/// `[[rr3-brain.model]]` 恰一 active 行；无表 → cloud 段 fallback 四元组。
/// fail-closed：active 数≠1、mode/api_format 不认、缺 base_url/model_id 一律
/// Err 点名行 name，不静默挑行。错误文案逐字对位 Python。
pub(crate) fn rr3_brain_model_row(doc: &Value) -> Result<Rr3ModelRow, String> {
    let rows = rr3_model_rows(doc)?;
    if rows.is_empty() {
        return rr3_model_legacy(doc);
    }
    // 行名是面板可见身份（列表/按名操作都消费），逐行校验——不能只校验 active
    // 行：非 active 行的坏名会让面板列出一行永远点不动的模型。
    for r in rows {
        rr3_row_name(r)?;
    }
    rr3_model_act(rr3_model_pick(rows)?)
}

/// 取 [[rr3-brain.model]] 行表：缺键/Null = 空表（走 legacy 四元组），非数组拒 boot
fn rr3_model_rows(doc: &Value) -> Result<&[Value], String> {
    let brain = doc
        .get("rr3-brain")
        .ok_or_else(|| "config 缺 [rr3-brain] 段".to_string())?;
    rr3_model_row_list(brain)
}

/// 行表形状：缺键/Null = 空表（走 legacy 四元组），非数组拒 boot。
fn rr3_model_row_list(brain: &Value) -> Result<&[Value], String> {
    match brain.get("model") {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(rows)) => Ok(rows.as_slice()),
        Some(_) => Err("config [[rr3-brain.model]] 须为行表（数组）".to_string()),
    }
}

/// 无模型行表 → 旧路径四元组：cloud 段 base_url + llm_model，key_ref=None 走
/// 通用环境变量键，mode=None 随全局档。cloud.base_url 是主机根（ASR/TTS 亦消费），
/// LLM 腿在此补成完整 API 根：路径为空补 `/v1`。
fn rr3_model_legacy(doc: &Value) -> Result<Rr3ModelRow, String> {
    let cloud = rr3_brain_sect(doc, "cloud")?;
    Ok(Rr3ModelRow {
        base_url: rr3_model_api_root(rr3_req_str(cloud, "cloud", "base_url")?),
        model_id: rr3_req_str(cloud, "cloud", "llm_model")?.to_string(),
        key_ref: None,
        mode: None,
    })
}

/// 在行表里挑唯一 active 行；非恰一行即拒（错误文案带全部行名，便于对表）
fn rr3_model_pick(rows: &[Value]) -> Result<&Value, String> {
    let names: Vec<String> = rows
        .iter()
        .map(|r| {
            r.get("name")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string()
        })
        .collect();
    let active: Vec<&Value> = rows
        .iter()
        .filter(|r| r.get("active").and_then(Value::as_bool) == Some(true))
        .collect();
    if active.len() != 1 {
        return Err(format!(
            "[[rr3-brain.model]] 须恰一行 active=true（现 {} 行: {}）",
            active.len(),
            rr3_py_list_repr(&names)
        ));
    }
    Ok(active[0])
}

/// active 行 → 投影四元组：mode 词表（api/local）、api_format（本批仅 openai）、
/// base_url/model_id 非空 + API 根形制、api_key_ref 双源引用归一
fn rr3_model_act(row: &Value) -> Result<Rr3ModelRow, String> {
    let name = rr3_row_name(row)?;
    let mode = rr3_row_mode(name, row)?;
    rr3_row_fmt(name, row)?;
    let base_url = row
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let model_id = row
        .get("model_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if base_url.is_empty() || model_id.is_empty() {
        return Err(format!("模型行 {name} 缺 base_url/model_id"));
    }
    rr3_base_url_check(&base_url).map_err(|e| format!("模型行 {name} {e}"))?;
    // key_ref 双源引用：`env:变量名` → 环境变量，裸名 → 面板 secrets 文件（语义
    // 承载在 cloud/llm.py，迁移件三落）；空白串折 None（Python strip() or None）
    let key_ref = row
        .get("api_key_ref")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(Rr3ModelRow {
        base_url,
        model_id,
        key_ref,
        mode: Some(mode),
    })
}

/// 行名（面板 ops 与错误文案的行身份）：缺键按 legacy 记 `?`，键在须非空字符串。
/// 批807：错型/空串会让面板 `active` 回 null 且按名操作永远找不到该行——配置
/// 看着合法、管理面静默失效，比缺名更该当场拒。
fn rr3_row_name(row: &Value) -> Result<&str, String> {
    let Some(v) = row.get("name") else {
        return Ok("?");
    };
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("模型行 name 须非空字符串，收到 {v}"))
}

/// 行 mode 词表（api/local；缺键缺省 api，键在须字符串，词表外点名带行名）。
/// 批804：显式错型不得静默回落缺省——`mode = 1` 若按 api 跑，local 行会被
/// 静默改走云端（费用与隐私都是策略面失效）。
fn rr3_row_mode(name: &str, row: &Value) -> Result<Rr3LlmMode, String> {
    let Some(v) = row.get("mode") else {
        return Ok(Rr3LlmMode::Api);
    };
    let s = v
        .as_str()
        .ok_or_else(|| format!("模型行 {name} mode 须字符串（api/local），收到 {v}"))?;
    match s {
        "api" => Ok(Rr3LlmMode::Api),
        "local" => Ok(Rr3LlmMode::Local),
        other => Err(format!(
            "模型行 {name} mode 不认: {other}（允许 api/local）"
        )),
    }
}

/// 行 api_format 门（本批仅 openai；缺键缺省 openai，键在须字符串）。
fn rr3_row_fmt(name: &str, row: &Value) -> Result<(), String> {
    let Some(v) = row.get("api_format") else {
        return Ok(());
    };
    let fmt = v
        .as_str()
        .ok_or_else(|| format!("模型行 {name} api_format 须字符串（本批仅 openai），收到 {v}"))?;
    if fmt != "openai" {
        return Err(format!(
            "模型行 {name} api_format 暂不支持: {fmt}（本批仅 openai）"
        ));
    }
    Ok(())
}

/// Python 列表 repr 形状（错误文案逐字对位）：`['a', 'b']`——单引号、逗号空格。
fn rr3_py_list_repr(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
    format!("[{}]", quoted.join(", "))
}
