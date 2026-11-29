// SPDX-License-Identifier: Apache-2.0
//! PCM 字节面：点名申报与缓冲实收对账、s16le 字节列 → 样点。

/// tts PCM 缓冲对账（MC-1）：点名申报的 `pcm_bytes` vs 缓冲实收。少 = 半流
/// （发布侧断流/坏帧弃置），多 = 残留（上轮余量未清）——皆拒，拒因带缺口
/// 字节。下界（批N4 件六 I-21①）：申报 0 字节一律拒——`buffered == pcm_bytes`
/// 的等式判据会把"什么都没发"当"全发到了"（云 200 空体 → (0,0) → Ok →
/// `played_ms=0` → 计 ok 的静默假成功口），无流不静默。判定纯函数化：记账
/// （tts_play_reject）与清缓冲归调用方。
pub(crate) fn rr3_pcm_integrity(pcm_bytes: u64, buffered: usize) -> Result<(), String> {
    if pcm_bytes == 0 {
        return Err("tts PCM 点名申报 0 字节（空体无流，I-21① 下界拒），弃播".to_string());
    }
    let buffered = buffered as u64;
    if buffered == pcm_bytes {
        return Ok(());
    }
    let (how, gap) = rr3_pcm_gap(pcm_bytes, buffered);
    Err(format!(
        "tts PCM 缓冲不完整（{how}）：点名申报 {pcm_bytes} 字节、缓冲实收 {buffered} 字节，缺口 {gap} 字节，弃播"
    ))
}

/// 缺口分类：少 = 半流，多 = 残留。
fn rr3_pcm_gap(pcm_bytes: u64, buffered: u64) -> (&'static str, u64) {
    if buffered < pcm_bytes {
        ("半流", pcm_bytes - buffered)
    } else {
        ("残留", buffered - pcm_bytes)
    }
}

/// s16le 字节列 → i16 样点：小端两两成对。brain 分帧保证偶数字节，尾部奇数
/// 字节不成样点，防御性丢弃（as_chunks 自带该语义）。
pub(crate) fn rr3_pcm_to_samples(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p))
        .collect()
}
