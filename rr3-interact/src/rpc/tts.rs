// SPDX-License-Identifier: Apache-2.0
//! TTS 载荷族：点名下钻、收流对账、起播水位、播放与应答体。
//!
//! 播放门（0ms 拒播 / 水位未达）与拒播计数记账留在本族；PCM 字节面判定在
//! [`super::pcm`]。错误文案渲染归本层（机制层零堆枚举，ADR-0019 修订 4）。

use rr3mod::BusHandle;
use serde_json::{json, Value};

use crate::app::boot::Rr3PlayerCfg;
use crate::domain::tts_buf::Rr3TtsPcmBuf;
use crate::face;
use crate::player;

use super::pcm::{rr3_pcm_integrity, rr3_pcm_to_samples};

/// player 机制错误的人读文案（批N24 件四，L-3 形状清理）：机制层零堆枚举
/// （`Rr3TtsPlayError`，HAL 错原样随行），文案在编排层渲染——`{e}` 走
/// `Rr3HalError` Display，与改前逐字一致（每句落在唯一一处）。
pub(crate) fn rr3_tts_err_text(e: &player::Rr3TtsPlayError) -> String {
    match e {
        player::Rr3TtsPlayError::Write(e) => format!("写播放面失败: {e}"),
    }
}

/// TTS 点名（MC-1 重铺 / MC-2 播放面参数）：参数校验 → PCM 缓冲对账（半流/
/// 残留皆拒，拒因路径同样清缓冲）→ 起播水位判定（fail-closed）→ 表情切 talk
/// → 样点增益 → 排空缓冲播放 → 恢复表情 → 回 played_ms。
/// 记账：拒 `tts_play_reject`、播成 `tts_play_ok`（收流帧另有 `tts_pcm_frames`）。
pub(crate) fn rr3_handle_tts(
    bus: &BusHandle,
    sink: &mut dyn rr_hal_api::Rr3AudioSink,
    face: &mut face::Rr3Face,
    tts_pcm: &mut Rr3TtsPcmBuf,
    args: &Value,
    player: &Rr3PlayerCfg,
) -> Result<Value, String> {
    let (text, pcm_bytes) = rr3_tts_parse_args(args)?;
    let mut samples = rr3_tts_take(bus, tts_pcm, pcm_bytes)?;
    let (played_ms, suspended) =
        rr3_tts_play_out(bus, sink, face, &mut samples, player, pcm_bytes)?;
    rr3_tts_log(&text, played_ms, pcm_bytes, player, suspended);
    Ok(rr3_tts_result(&text, played_ms))
}

/// 一轮播放的运维日志（字符数/毫秒/字节/增益/水位/挂起表情，一行对账）。
fn rr3_tts_log(
    text: &str,
    played_ms: u64,
    pcm_bytes: u64,
    player: &Rr3PlayerCfg,
    suspended: &'static str,
) {
    eprintln!(
        "tts: {} 字符播了 {played_ms}ms（PCM {pcm_bytes} 字节，gain {}%，水位 {}ms，talk 挂起 {suspended}）",
        text.chars().count(),
        player.volume_pct,
        player.prebuffer_ms
    );
}

/// 收流对账：点名字节数须与缓冲实收相等；不过即整缓冲作废并记拒播。
fn rr3_tts_take(
    bus: &BusHandle,
    tts_pcm: &mut Rr3TtsPcmBuf,
    pcm_bytes: u64,
) -> Result<Vec<i16>, String> {
    if let Err(e) = rr3_pcm_integrity(pcm_bytes, tts_pcm.rr3_tts_buf_len()) {
        bus.counter_bump("tts_play_reject", 1);
        tts_pcm.rr3_tts_buf_take();
        return Err(e);
    }
    Ok(rr3_pcm_to_samples(&tts_pcm.rr3_tts_buf_take()))
}

/// 起播水位 → 播放增益 → 挂起表情 → 播放 → 0ms 拒播与计数。返回 (播出毫秒,
/// 挂起前的表情名)。
fn rr3_tts_play_out(
    bus: &BusHandle,
    sink: &mut dyn rr_hal_api::Rr3AudioSink,
    face: &mut face::Rr3Face,
    samples: &mut [i16],
    player: &Rr3PlayerCfg,
    pcm_bytes: u64,
) -> Result<(u64, &'static str), String> {
    // 起播水位（MC-2）：对账通过即缓冲完整——`buffered == total` 是对账蕴含的
    // 架构事实，两处如实传同一值。判据显式在场（legacy 0cf029e 语义：达水位
    // 才起播、流完整未攒满也播）；流式化（增补轮五批E）后 buffered < total 的
    // 真分支接管起播时机。fail-closed：不过即拒（拒因点名水位）。
    let total_ms = samples.len() as u64 * 1000 / player::RR3_TTS_SAMPLE_RATE as u64;
    rr3_play_gate(bus, total_ms, player.prebuffer_ms)?;
    // 播放增益（MC-2）：config 注入的 volume_pct 整型饱和缩放，播放前就地生效
    player::rr3_tts_apply_gain(samples, player.volume_pct);
    let suspended = face.rr3_face_begin_talk();
    let played_ms = player::rr3_tts_play(sink, samples).map_err(|e| rr3_tts_err_text(&e));
    face.rr3_face_end_talk();
    let played_ms = played_ms?;
    rr3_play_zero_gate(bus, played_ms, pcm_bytes)?;
    Ok((played_ms, suspended))
}

/// 播出 0ms 不得记 ok（批N4 件六 I-21①）：对账通过但样点不足一个毫秒窗
/// （<16 样点）对用户等于没听见——按业务失败折 error 应答（brain 侧 audible
/// 不计，B-16① 拆账判据），与传输失败分账不折成功。
fn rr3_play_zero_gate(bus: &BusHandle, played_ms: u64, pcm_bytes: u64) -> Result<(), String> {
    if played_ms == 0 {
        bus.counter_bump("tts_play_reject", 1);
        return Err(format!(
            "tts 播出 0ms（PCM {pcm_bytes} 字节对账通过但不足 1ms 窗口），不得记 ok（I-21①）"
        ));
    }
    bus.counter_bump("tts_play_ok", 1);
    Ok(())
}

/// 起播水位判据（MC-2）：对账通过即缓冲完整，`buffered == total` 是对账蕴含的
/// 架构事实；不过即拒（拒因点名水位，fail-closed）。
fn rr3_play_gate(bus: &BusHandle, total_ms: u64, prebuffer_ms: u64) -> Result<(), String> {
    if !player::rr3_prebuffer_ready(total_ms, total_ms, prebuffer_ms) {
        bus.counter_bump("tts_play_reject", 1);
        return Err(format!(
            "起播水位未达：缓冲 {total_ms}ms < 水位 {prebuffer_ms}ms（prebuffer_ms），弃播"
        ));
    }
    Ok(())
}

// ---------- 载荷组装面（0.0.5 批I I-8：上移承载层，ADR-0019 修订 4） ----------
// 件的对外契约面 = 结构体 + 判定函数；点名下钻（parse_args）与应答体（result）
// 的 Value 生产归本文件，线上字节逐字不变（用例随迁继续守字节面）。

/// TTS 点名下钻（MC-1）：`text` 必填且须非空字符串；`pcm_bytes` 必填——本轮
/// PCM 的字节总数，播放面对账收流缓冲完整性的唯一判据（无流不静默）。校验
/// 失败返回 `Err`，由调用方折成 error 应答（请求-应答语义，不当致命错误）。
pub(crate) fn rr3_tts_parse_args(args: &Value) -> Result<(String, u64), String> {
    let text = rr3_tts_text(args)?;
    let pcm_bytes = args
        .get("pcm_bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("{} 缺 integer 参数 pcm_bytes", player::RR3_TTS_TOPIC))?;
    Ok((text, pcm_bytes))
}

/// text 取值：必填且非空字符串。
fn rr3_tts_text(args: &Value) -> Result<String, String> {
    let text = args
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{} 缺 string 参数 text", player::RR3_TTS_TOPIC))?;
    if text.is_empty() {
        return Err(format!("{} 的 text 不能为空", player::RR3_TTS_TOPIC));
    }
    Ok(text.to_string())
}

/// `rr3-interact/tts/text` 的应答体：实际播出的毫秒数与计费字符数
/// （played_ms 由实收样点导出，与字符数脱钩，一并回给调用方对表）。
pub(crate) fn rr3_tts_result(text: &str, played_ms: u64) -> Value {
    json!({ "played_ms": played_ms, "chars": text.chars().count() })
}
