// SPDX-License-Identifier: Apache-2.0
//! rr3-interact 协议层门面（ADR-0017 五层表协议层；批387 按载荷族分件）。
//!
//! 本文件只留 ops 槽快照（白名单组体）与分件再导出：TTS 载荷与播放门在
//! [`tts`]、表情载荷在 [`face`]、PCM 对账与样点转换在 [`pcm`]。三件的对外
//! 符号按原可见性再导出，`dispatch` 的 `crate::rpc::*` 调用点与线上字节不变。
//!
//! 载荷组装面（0.0.5 批I I-8，ADR-0019 修订 4）：件的对外契约面 = 结构体 +
//! 判定函数；点名下钻与应答体 Value 生产归本层，用例随迁继续守字节面。

use serde_json::{json, Value};

use crate::app::boot::Rr3InteractCfg;

mod face;
mod pcm;
mod tts;

pub(crate) use face::{rr3_face_err_text, rr3_face_result, rr3_handle_face};
pub(crate) use tts::{rr3_handle_tts, rr3_tts_err_text};

/// 本模块 exposes 的 ops 槽快照读口（批N4 件九二，module.toml [rpc].exposes 同源）：
/// 白名单组体应答，槽名与 assemble.toml/composite.toml 槽表申报同源
/// （门 d covers 申报的对账面）
pub(crate) const RR3_OPS_LIST_TOPIC: &str = "rr3-interact/ops/list";

/// `rr3-interact/ops/list` 应答体（批N4 件九二，面板 /api/interact/ops 读口）：
/// ops 槽快照，**白名单组体**——槽名与 assemble.toml/composite.toml 槽表申报
/// 同源（face/player/panel/selftest 四组，门 d covers 申报的对账面），config
/// 其余键一律不进应答。组合件级七槽（件五 I-17/I-18② 数据化）住 face_tick_ms/
/// selftest_face_expect/panel 五限额，键 = 槽名逐字。
pub(crate) fn rr3_interact_ops(cfg: &Rr3InteractCfg) -> Value {
    json!({
        "face": {
            "non_pointable": cfg.face.non_pointable,
            "default_expression": cfg.face.default_expr,
            "face_tick_ms": cfg.face.face_tick_ms,
        },
        "player": {
            "prebuffer_ms": cfg.player.prebuffer_ms,
            "volume_pct": cfg.player.volume_pct,
        },
        "panel": {
            "panel_max_conns": cfg.panel.max_conns,
            "panel_read_timeout_ms": cfg.panel.read_timeout_ms,
            "panel_header_limit": cfg.panel.header_limit,
            "panel_body_limit": cfg.panel.body_limit,
            "panel_call_timeout_ms": cfg.panel.call_timeout_ms,
        },
        "selftest": {
            "selftest_face_expect": cfg.selftest.face_expect,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::face::rr3_face_parse_args;
    use super::pcm::{rr3_pcm_integrity, rr3_pcm_to_samples};
    use super::tts::{rr3_tts_parse_args, rr3_tts_result};
    use super::*;
    use crate::domain::tts_buf::Rr3TtsPcmBuf;
    use crate::face::{Rr3Face, Rr3FaceSetError};
    use crate::player::Rr3TtsPlayError;

    /// 点名下钻与应答体形状（用例自件面随迁，I-8：承载层守字节面）。
    #[test]
    fn args_result_shapes() {
        assert_eq!(
            rr3_tts_parse_args(&json!({ "text": "hi", "pcm_bytes": 640 })).unwrap(),
            ("hi".to_string(), 640)
        );
        for bad in [
            json!({}),
            json!({ "text": 3 }),
            json!({ "text": "" }),
            json!({ "text": null }),
            json!({ "text": "hi" }), // 缺 pcm_bytes（对账判据必带）
            json!({ "text": "hi", "pcm_bytes": "640" }), // 非整数
            json!({ "text": "hi", "pcm_bytes": -1 }), // 负数不成字节
        ] {
            assert!(rr3_tts_parse_args(&bad).is_err(), "{bad}");
        }
        assert_eq!(
            rr3_face_parse_args(&json!({ "expression": "blink" })).unwrap(),
            "blink"
        );
        assert!(rr3_face_parse_args(&json!({})).is_err());
        assert!(rr3_face_parse_args(&json!({ "expression": 1 })).is_err());

        let r = rr3_tts_result("你好", 120);
        assert_eq!(r["played_ms"], 120);
        assert_eq!(r["chars"], 2);
        assert_eq!(r.as_object().unwrap().len(), 2, "tts 应答两字段无加戏: {r}");
        assert_eq!(r.get("topic"), None, "应答体不带 topic");
        let r = rr3_face_result("talk", "idle");
        assert_eq!(r["expression"], "talk");
        assert_eq!(r["previous"], "idle");
        assert_eq!(
            r.as_object().unwrap().len(),
            2,
            "face 应答两字段无加戏: {r}"
        );
        assert_eq!(r.get("topic"), None, "应答体不带 topic");
    }

    /// tts PCM 缓冲对账（MC-1）：完整 = 过；半流/残留 = 拒且缺口字节进拒因；
    /// 零字节申报一律拒（I-21① 下界：(0,0) 不再是合法通过态）
    #[test]
    fn tts_pcm_rej_streams() {
        assert_eq!(rr3_pcm_integrity(640, 640), Ok(()));
        let e = rr3_pcm_integrity(1920, 640).unwrap_err();
        assert!(e.contains("半流") && e.contains("1280"), "{e}");
        let e = rr3_pcm_integrity(640, 1280).unwrap_err();
        assert!(e.contains("残留") && e.contains("640"), "{e}");
        let e = rr3_pcm_integrity(1920, 0).unwrap_err();
        assert!(e.contains("半流"), "空缓冲必拒（无流不静默）: {e}");
        let e = rr3_pcm_integrity(0, 0).unwrap_err();
        assert!(
            e.contains("0 字节"),
            "(0,0) 恒拒（I-21① 静默假成功口）: {e}"
        );
        let e = rr3_pcm_integrity(0, 640).unwrap_err();
        assert!(e.contains("0 字节"), "零申报有残留同样拒: {e}");
    }

    /// s16le 字节列 → i16 样点：小端两两成对，奇数尾字节防御性丢弃
    #[test]
    fn pcm_bytes_pairs() {
        assert_eq!(rr3_pcm_to_samples(&[0x34, 0x12]), vec![0x1234]);
        assert_eq!(rr3_pcm_to_samples(&[0x00, 0x80]), vec![i16::MIN]);
        assert!(rr3_pcm_to_samples(&[0x01]).is_empty());
    }

    /// 跨语言一致性（MC-1③）：`contracts/wire/golden/tts-pcm-frames.json` 是 Python
    /// 腿（rr3-brain 分帧）与本腿共读的同一份基准——把 golden 帧列逐帧解码入
    /// 收流缓冲，拼接流必须逐字节还原基准 PCM，seq/ms 同拍（两侧各自的单测钉
    /// 语义，这条钉"同一份字节基准两侧对得上"）。
    #[test]
    fn tts_pcm_buf_vector() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contracts/wire/golden/tts-pcm-frames.json");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("读 golden {}: {e}", path.display()));
        let g: Value = serde_json::from_str(&text).expect("golden JSON 解析");

        fn hex_decode(s: &str) -> Vec<u8> {
            s.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
                .collect()
        }

        let mut buf = Rr3TtsPcmBuf::default();
        let mut seqs: Vec<u64> = Vec::new();
        let mut mss: Vec<u64> = Vec::new();
        for f in g["frames"].as_array().expect("golden frames 数组") {
            seqs.push(f["seq"].as_u64().expect("帧缺 seq"));
            mss.push(f["ms"].as_u64().expect("帧缺 ms"));
            buf.rr3_tts_buf_push(f["pcm_b64"].as_str().expect("帧缺 pcm_b64"))
                .expect("golden 帧 base64 必须合法");
        }
        assert_eq!(seqs, vec![1, 2, 3], "seq 从水位 0 起逐帧 +1");
        assert_eq!(mss, vec![20, 20, 10], "整块 20ms、尾块按实算");

        let want = hex_decode(g["pcm_hex"].as_str().expect("缺 pcm_hex"));
        assert_eq!(buf.rr3_tts_buf_len(), want.len(), "收流字节数 == 基准 PCM");
        assert_eq!(buf.rr3_tts_buf_take(), want, "收流拼接逐字节还原基准 PCM");
        // 1600 字节 = 800 样点 = 50ms（20ms×2 + 10ms）：解码产物可直接喂播放面
        let samples = rr3_pcm_to_samples(&want);
        assert_eq!(samples.len(), 800);
        assert_eq!(samples.len() as u64 * 1000 / 16000, 50);
    }

    /// 注入集经组合件透传进件面判定（I-11 端到端）：缺省排除 talk；放开则 talk 可点名
    #[test]
    fn non_flows_face() {
        let mut f = Rr3Face::default();
        let err = rr3_handle_face(&mut f, &json!({ "expression": "talk" }), &["talk"]).unwrap_err();
        assert!(err.contains("不可被点名"), "talk 被排除集拒: {err}");
        let ok = rr3_handle_face(&mut f, &json!({ "expression": "talk" }), &[]).unwrap();
        assert_eq!(ok["expression"], "talk", "空集放开 talk 点名");
    }

    /// 错误文案逐字钉死（批N24 件四，L-3 形状清理的对账单测）：机制层改交
    /// 零堆枚举后，编排层渲染的 `String` 必须与改前逐字一致（线上契约面）。
    #[test]
    fn face_error_verbatim() {
        let e = Rr3FaceSetError::UnknownExpression("wink");
        assert_eq!(
            rr3_face_err_text(&e, &["talk"]),
            "rr3-interact/face/expression 不认表情 \"wink\"（允许 idle/blink/talk/think/happy/listen/turn/charA/charB/charC/charD/charE/charF/charG/charH/charI/charJ/charK/charL/charM/charN/charO/charP/charQ/charR/charS/charT/charU/charV/charW/charX/charY/charZ/char0/char1/char2/char3/char4/char5/char6/char7/char8/char9/sleepy/surprised/angry/sad/confused/focus/love/dizzy/scared）"
        );
        let e = Rr3FaceSetError::NonPointable("talk");
        assert_eq!(
            rr3_face_err_text(&e, &["talk"]),
            "talk 不可被点名（本形态不可点名集 talk）"
        );
        let e = Rr3FaceSetError::NonPointable("talk");
        assert_eq!(
            rr3_face_err_text(&e, &[]),
            "talk 不可被点名（本形态不可点名集 (空)）",
            "空集渲染 (空)（rr3_unpointable_join 同款口径）"
        );
    }

    /// tts 错误文案逐字钉死（批N24 件四）：`{e}` 走 `Rr3HalError` Display
    /// （HAL 错文本随行原样）。
    #[test]
    fn tts_error_verbatim() {
        let e = Rr3TtsPlayError::Write(rr_hal_api::Rr3HalError::Busy);
        assert_eq!(rr3_tts_err_text(&e), "写播放面失败: HAL 设备忙");
    }
}
