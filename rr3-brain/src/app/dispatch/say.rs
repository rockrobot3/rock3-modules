// SPDX-License-Identifier: Apache-2.0
//! 播报流水线（批841/842）：应答断句、逐片合成下发与点名播放；片间合成走
//! 预取线程，播放与下一片合成并行。

use std::sync::mpsc;

use super::*;
use crate::adapters::cloud::Rr3TtsClient;
use crate::tts::rr3_split_sentences;

/// 预取通道容量（批842）：只领先一片——合成下一片的同时播当前片；再大只是
/// 多占内存、拉长弃轮后线程的存活期，不会进一步缩短片间停顿。
const RR3_SAY_PREFETCH: usize = 1;

/// 播报单元：待合成文本 ＋ 可复用 PCM（唤醒固定应答的启动预合成）。
pub(super) struct Rr3SayUnit {
    text: String,
    pcm: Option<Vec<u8>>,
}

/// 一轮播报的产物（`rr3_turn_say` 出、主编排消费）：`first_ms` = 首片（意图广播
/// 已下发）时长，`total_ms` = 各片时长合计，`units` = 实际点名播放的片数，
/// `played_ms` = 播放回执合计。
pub(super) struct Rr3Said {
    pub(super) tts_cost_ms: u128,
    pub(super) ready_ms: u128,
    pub(super) first_ms: u64,
    pub(super) total_ms: u64,
    pub(super) units: usize,
    pub(super) actions_n: usize,
    pub(super) played_ms: u64,
}

impl Rr3BrainDispatcher {
    /// 播报单元（批841）：唤醒固定应答 = 整段一片（命中启动预合成 PCM，绝不切碎
    /// ——切碎即失去"零合成延迟"的唯一优势）；LLM 应答按句切（原子件
    /// [`rr3_split_sentences`]；纯空白应答出空表，由 [`Self::rr3_turn_say`] 弃轮）。
    pub(super) fn rr3_turn_units(&self, reply: &Rr3TurnReply) -> Vec<Rr3SayUnit> {
        if reply.ack {
            return vec![Rr3SayUnit {
                text: reply.text.clone(),
                pcm: self.wake_ack_pcm.clone(),
            }];
        }
        rr3_split_sentences(&reply.text)
            .into_iter()
            .map(|text| Rr3SayUnit {
                text: text.to_string(),
                pcm: None,
            })
            .collect()
    }

    /// 逐片播报（批841/842）：每片 合成 → 下发 → 点名播放。首片单独走"意图广播
    /// → 起播"（批838 语义：动作在播报期间执行，不等说完）；失败两档——首片合成
    /// 失败 = 整轮弃（旧语义，None），后续片失败 = 播报截断（已播部分照账：
    /// 应答文本已产出，`rounds_replied` 不受影响）。
    ///
    /// 预取（批842）：首片起播的同时，后台线程按序合成剩余片（容量 1，只领先
    /// 一片）——云端合成耗时被当前片播放吃掉，片间不再出现"合成停顿"；起播
    /// 到播完是连续音流。`tts_cost_ms` 因此是播报段墙钟（合成与播放重叠），
    /// 不再是"纯合成耗时"。
    pub(super) fn rr3_turn_say<B: Rr3TurnBus>(
        &mut self,
        bus: &B,
        trace: u64,
        user_text: &str,
        reply_text: &str,
        units: Vec<Rr3SayUnit>,
        asr_started: Instant,
    ) -> Result<Option<Rr3Said>, String> {
        let tts_started = Instant::now();
        let mut rest = units.into_iter();
        let Some(first) = rest.next() else {
            return Ok(None);
        };
        let Some(mut pcm) = self.rr3_unit_pcm(bus, trace, &first) else {
            return Ok(None);
        };
        let prefetched = rr3_say_prefetch(self.clients.tts.clone(), rest.map(|u| u.text).collect());
        let first_ms = Self::rr3_pcm_ms(&mut pcm);
        // 意图→动作映射在 brain（策略层唯一归属，0.0.3 Q1 裁定）：结构化 actions
        // 随 intent/result 广播，执行器按 exposes 归属门各自认领（brain 不单播不
        // 等待）；只喂 user_text，机器人自己的 reply_text 不参与匹配。tts_ms = 已
        // 下发首片时长（逐句流水线口径，schema 描述同源）。
        let actions_n = self.rr3_turn_broadcast(bus, trace, user_text, reply_text, first_ms)?;
        let mut said = Rr3Said {
            tts_cost_ms: 0,
            ready_ms: asr_started.elapsed().as_millis(),
            first_ms,
            total_ms: first_ms,
            units: 1,
            actions_n,
            played_ms: self.rr3_turn_play(bus, trace, &first.text, &pcm)?,
        };
        for (text, res) in prefetched {
            let mut pcm = match res {
                Ok(pcm) => pcm,
                Err(e) => {
                    bus.counter_bump("tts_fail", 1);
                    eprintln!(
                        "轮次 {trace}: 第 {} 片合成失败，播报截断（已播 {}ms，{e}）",
                        said.units + 1,
                        said.total_ms
                    );
                    break;
                }
            };
            let ms = Self::rr3_pcm_ms(&mut pcm);
            said.played_ms += self.rr3_turn_play(bus, trace, &text, &pcm)?;
            said.total_ms += ms;
            said.units += 1;
        }
        said.tts_cost_ms = tts_started.elapsed().as_millis();
        if said.played_ms > 0 {
            bus.counter_bump("rounds_audible", 1);
        }
        Ok(Some(said))
    }

    /// 单片 PCM：命中预合成缓存直用（唤醒固定应答），否则按片合成；失败记
    /// `tts_fail` 并回 None（弃轮/截断的分档归调用方）。
    fn rr3_unit_pcm<B: Rr3TurnBus>(
        &mut self,
        bus: &B,
        trace: u64,
        unit: &Rr3SayUnit,
    ) -> Option<Vec<u8>> {
        if let Some(pcm) = &unit.pcm {
            return Some(pcm.clone());
        }
        match self
            .clients
            .tts
            .rr3_synthesize(&unit.text, RR3_TTS_SAMPLE_RATE)
        {
            Ok(pcm) => Some(pcm),
            Err(e) => {
                bus.counter_bump("tts_fail", 1);
                eprintln!(
                    "轮次 {trace}: TTS 合成失败（'{}'，{e}）",
                    rr3_log_text(&unit.text)
                );
                None
            }
        }
    }

    /// 单片语音下行：先按 MCP-1 的形状分帧发布 tts_pcm（stream），再走事务面点名
    /// interact 的 tts/text——点名是"该不该播"的**唯一判据**，流只是载荷通路
    /// （§20 第 1 条 (a)）。返回本片播出毫秒（点名失败折 0 并留痕：一片失败不该
    /// 吞掉整轮其余片）；`rounds_audible` 按轮一次，记账归调用方（B-16①）。
    fn rr3_turn_play<B: Rr3TurnBus>(
        &mut self,
        bus: &B,
        trace: u64,
        text: &str,
        pcm: &[u8],
    ) -> Result<u64, String> {
        // 点名的 args 带 pcm_bytes，供播放面校验缓冲完整性（半流/空缓冲不静默，MC-1）。
        self.pcm_seq = rr3_publish_tts_pcm(bus, pcm, self.pcm_seq)?;
        let reply = bus
            .call(
                RR3_TOPIC_TTS,
                &json!({ "text": text, "pcm_bytes": pcm.len() }),
                Duration::from_secs_f64(self.cfg.call_timeout_s),
            )
            .unwrap_or_else(|e| {
                eprintln!("轮次 {trace}: interact 播放点名失败（{e}）");
                Value::Null
            });
        // 播出毫秒即"用户听得见"的判据：Null/串/0 一律折 0（Python isinstance 同形）。
        Ok(reply
            .get("played_ms")
            .and_then(Value::as_f64)
            .filter(|ms| *ms > 0.0)
            .unwrap_or(0.0) as u64)
    }

    /// 应答 PCM 折算毫秒：奇数长度截尾（Python `reply_pcm[:-1]` 同形状）后按 16k 计。
    fn rr3_pcm_ms(pcm: &mut Vec<u8>) -> u64 {
        if pcm.len() % 2 == 1 {
            pcm.pop();
        }
        let samples = pcm.len() as u64 / 2;
        samples / 16_000 * 1000 + samples % 16_000 * 1000 / 16_000
    }
}

/// 预取合成（批842）：待播片按序在后台线程合成，逐片回 `(文本, 结果)`。接收端
/// 提前消失（首片弃轮/播放点名写失败/截断 break）时下一次 send 即返回 Err，
/// 线程自行退出——不做取消协议，也不留守护线程。客户端只持 base_url/model/
/// timeout 三个值，克隆进线程即与主循环解耦（不共享可变状态）。
pub(super) fn rr3_say_prefetch(
    tts: Rr3TtsClient,
    texts: Vec<String>,
) -> mpsc::Receiver<(String, Result<Vec<u8>, String>)> {
    let (tx, rx) = mpsc::sync_channel(RR3_SAY_PREFETCH);
    std::thread::spawn(move || {
        for text in texts {
            let res = tts.rr3_synthesize(&text, RR3_TTS_SAMPLE_RATE);
            if tx.send((text, res)).is_err() {
                return;
            }
        }
    });
    rx
}
