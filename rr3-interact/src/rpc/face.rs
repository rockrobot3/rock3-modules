// SPDX-License-Identifier: Apache-2.0
//! 表情载荷族：点名下钻、切换执行、应答体与错误文案。

use serde_json::{json, Value};

use crate::face;

/// face 机制错误的人读文案（批N24 件四，L-3 形状清理）：机制层零堆枚举
/// （`Rr3FaceSetError`，拒因数据随枚举走），文案在编排层渲染——线上字节
/// 与改前逐字一致（契约面）。白名单连接串用常量投影（渲染不再 join 落堆）；
/// 不可点名集是 config 注入的运行时数据，渲染面经
/// `rr3_unpointable_join` 组装（每句落在唯一一处）。
pub(crate) fn rr3_face_err_text(e: &face::Rr3FaceSetError, non_pointable: &[&str]) -> String {
    match e {
        face::Rr3FaceSetError::UnknownExpression(expr) => format!(
            "{} 不认表情 {expr:?}（允许 {}）",
            face::RR3_FACE_TOPIC,
            face::RR3_FACE_EXPRESSIONS_JOINED
        ),
        face::Rr3FaceSetError::NonPointable(expr) => format!(
            "{expr} 不可被点名（本形态不可点名集 {}）",
            face::rr3_unpointable_join(non_pointable)
        ),
    }
}

/// 表情点名：校验并切换，回 `{"expression","previous"}`。`non_pointable` = 本形态
/// 不可点名集（I-11：config 注入，透传给件面判定）。
pub(crate) fn rr3_handle_face(
    face: &mut face::Rr3Face,
    args: &Value,
    non_pointable: &[&str],
) -> Result<Value, String> {
    let expr = rr3_face_parse_args(args)?;
    let (current, previous) = face
        .rr3_face_set(&expr, non_pointable)
        .map_err(|e| rr3_face_err_text(&e, non_pointable))?;
    Ok(rr3_face_result(current, previous))
}

/// 表情点名下钻：`expression` 必填。合法性交给 [`face::Rr3Face::rr3_face_set`]
/// （错误信息里带白名单，这里不做两遍）。
pub(crate) fn rr3_face_parse_args(args: &Value) -> Result<String, String> {
    args.get("expression")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{} 缺 string 参数 expression", face::RR3_FACE_TOPIC))
}

/// `rr3-interact/face/expression` 的应答体：切换后的表情与切换前的表情。
pub(crate) fn rr3_face_result(current: &str, previous: &str) -> Value {
    json!({ "expression": current, "previous": previous })
}
