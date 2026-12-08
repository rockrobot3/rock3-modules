// SPDX-License-Identifier: Apache-2.0
//! rr3-sense 接入层（0.0.8 W-A 批3 拆分，ADR-0017 五层表接入层）。
//!
//! config schema 解析（自原 composite.rs 迁入：缺键回落默认、类型错显式报错、
//! frame_ms/window_ms 收敛留痕——文案是装配观测面，逐字不变）＋ 音频源选择与
//! 开机探活编排（打开失败 Err 上抛：fail-closed 显式回错，不静默带病常驻也不
//! 给"没有音频源还常驻"的假活）。本层零业务 match——策略量经 config 数据化
//! 注入（阈值/档界/门控窗/反射环开关，机制件零策略载荷）。config 路径解析
//! （RR3_SENSE_CONFIG_ENV 覆盖 + manifest 同目录缺省）已随批0 并入 rr3mod
//! `load_config_text` 单点，本层不再持有路径段（0.0.5 批I S-1 与 power/connect
//! 同口径，批N28 单点收口）。

use rr_hal::backend::rr3_audio_source_cmd;
use rr_hal::backend::Rr3AudioCmdProducer;
use rr_hal::backend::{rr3_backend_resolve, RR3_BACKEND_PLACEHOLDER};
use rr_hal_api::Rr3AudioCfg;
use rr_hal_api::Rr3AudioSource;

use crate::capture::Rr3AudioConfig;
use crate::vad::Rr3VadConfig;
use rr_audio_mech::Rr3VadTune;

mod caps;

/// 启动自述：四面 SURFACE 链式打印（装配段原序逐字沿用）。
pub(crate) fn rr3_sense_surface() {
    eprintln!("rr3-sense {} (M3 实装)", rr_ipc::rr3_build_version());
    for line in crate::capture::SURFACE
        .iter()
        .copied()
        .chain(crate::vad::SURFACE.iter().copied())
        .chain(crate::env::SURFACE.iter().copied())
        .chain(crate::imu::SURFACE.iter().copied())
    {
        eprintln!("  {line}");
    }
}

/// 音频源探活返回：源 + 命令旁路 + 后端名（错误文案复用）+ 开源形状（采集拍复用）
pub(crate) type Rr3SenseProbe = (
    Box<dyn Rr3AudioSource>,
    Option<Rr3AudioCmdProducer>,
    &'static str,
    Rr3AudioCfg,
);

/// 音频源选择 + 开机探活编排：[`rr3_audio_source_cmd`] 后端选择
/// （反射环命令旁路随源给出，None = 后端无旁路）＋ open 探活（打开失败 Err
/// 上抛）。「音频源就绪」回显归本编排（方案 §4.3 映射表字面）。返回四元——
/// 源、命令旁路、后端名（"读帧失败({backend})"文案复用）、开源形状（采集拍
/// 构造 `Rr3PcmStream` 复用）。
pub(crate) fn rr3_sense_probe(cfg: &Rr3SenseConfig) -> Result<Rr3SenseProbe, String> {
    let (mut source, cmd_tx, backend) = rr3_audio_source_cmd();
    rr3_reflex_warn(cfg, cmd_tx.is_some(), backend);
    // 采集配置按 config 真值开（R14：channels>1 即双麦期；默认 1 声道与旧硬编码逐点等价）
    let open_cfg = Rr3AudioCfg {
        sample_rate_hz: cfg.audio.sample_rate,
        channels: cfg.audio.channels,
        bit_depth: 16,
    };
    source
        .open(open_cfg)
        .map_err(|e| format!("打开音频源({backend})失败: {e}"))?;
    eprintln!(
        "音频源就绪: backend={backend} rate={} ch={} frame_ms={}",
        cfg.audio.sample_rate, cfg.audio.channels, cfg.audio.frame_ms
    );
    // 面选择摘要（可定位一行）：全局 hal 档 + 采集面后端 + 关键形状 + 反射环开关
    eprintln!(
        "面选择: hal={} audio={backend} rate={} ch={} frame_ms={} doa_window_ms={} reflex={}",
        rr3_backend_resolve().unwrap_or(RR3_BACKEND_PLACEHOLDER),
        cfg.audio.sample_rate,
        cfg.audio.channels,
        cfg.audio.frame_ms,
        cfg.doa.window_ms,
        if cfg.reflex.enable { "on" } else { "off" }
    );
    Ok((source, cmd_tx, backend, open_cfg))
}

/// 反射环启用的后端门：宿主（Linux/macOS）没有 ESP32 桥的命令旁路，pan 指令
/// 走总线点名 `rr3-act/servo/command`；espidf 档无旁路才是真缺口，点名。
fn rr3_reflex_warn(cfg: &Rr3SenseConfig, has_cmd: bool, backend: &str) {
    if !cfg.reflex.enable || has_cmd {
        return;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    eprintln!("反射环: 后端 {backend} 无板侧命令旁路，pan 指令走总线 rr3-act/servo/command");
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    eprintln!(
        "rr3-sense: 反射环已启用但后端 {backend} 无命令旁路，转头指令无处可去（仅 esp32 档承载）"
    );
}

/// 模块全量运行期配置（自原 composite.rs 迁入，逐字）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rr3SenseConfig {
    pub audio: Rr3AudioConfig,
    pub vad: Rr3VadConfig,
    /// 自适应阈值剖面（批839）：`None` = 关闭（阈值按 `vad` 静态值）；
    /// `Some` = 每 ~2.56s 空闲窗按底噪中位整定一次（机制在 `rr-audio-mech::noise`）。
    pub vad_tune: Option<Rr3VadTune>,
    pub doa: Rr3DoaConfig,
    pub reflex: Rr3ReflexConfig,
}

/// DoA 判向配置（B批 b3b 起 TDOA 判向窗口径）：
/// - `bin_threshold_deg`：三档分档边界（S-5，原件内常量迁此）；
/// - `window_ms`：判向窗长（onset 时 ring 回看窗，0 收敛 1000 留痕）；
/// - `window_rms_min`：窗能量门（任一采集帧 rms ≥ 此值才算有声窗，0 = 门全开）；
/// - `mic_baseline_mm`：双麦间距（物理 lag 上限与 sinθ 反演的几何量，0 报错）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rr3DoaConfig {
    pub bin_threshold_deg: i32,
    pub window_ms: u64,
    pub window_rms_min: i64,
    pub mic_baseline_mm: u32,
}

/// 反射环配置（B批 b2）：策略量全部数据化。代码缺省 `enable = false`——不显式
/// 开（config-esp32.toml 档开）行为与旧版逐点等价：无门控无转头，纯采集照旧。
/// - `deadband_deg`：判向死区（|deg| < 死区不转头，正前方说话免抖动）；
/// - `gate_tail_ms`：TTS 帧流停后门保持开的尾窗（扬声器回声拖尾）；
/// - `gate_gap_ms`：tts_pcm 帧间隔超过此值判新一轮播放（门控累计重置）；
/// - `nod_deg`：点头示意行程（**相对 tilt 中位**的上仰角，0 = 不做点头手势；
///   0.0.8 批"转完点头"策略量，板侧行程 fail-closed 裁决，宿主不猜行程）；
/// - `nod_delay_ms`：pan 下发后等舵机到位的间隔（点头起点，须 ≥ pan 动作时长）；
/// - `nod_hold_ms`：回中位（点头蓄势位）到上仰的驻留时长（手势可见性）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rr3ReflexConfig {
    pub enable: bool,
    pub deadband_deg: i32,
    pub gate_tail_ms: u64,
    pub gate_gap_ms: u64,
    pub nod_deg: i32,
    pub nod_delay_ms: u64,
    pub nod_hold_ms: u64,
}

impl Default for Rr3SenseConfig {
    fn default() -> Self {
        Self {
            audio: Rr3AudioConfig {
                sample_rate: 16000,
                channels: 1,
                frame_ms: 20,
            },
            vad: Rr3VadConfig::default(),
            vad_tune: None,
            doa: Rr3DoaConfig {
                bin_threshold_deg: 30,
                window_ms: 1000,
                window_rms_min: 800,
                mic_baseline_mm: 150,
            },
            reflex: Rr3ReflexConfig {
                enable: false,
                deadband_deg: 10,
                gate_tail_ms: 1000,
                gate_gap_ms: 500,
                nod_deg: 0,
                nod_delay_ms: 500,
                nod_hold_ms: 200,
            },
        }
    }
}

/// 段解析器签名（装配面单表循环；四段同形）。
type Rr3SenseParser = fn(Option<&toml::Value>, &mut Rr3SenseConfig) -> Result<(), String>;

/// 解析配置文本：缺键回落默认，类型错显式报错（不静默吞）。
pub(crate) fn rr3_sense_cfg_parse(text: &str) -> Result<Rr3SenseConfig, String> {
    let root: toml::Value = text
        .parse()
        .map_err(|e| format!("配置不是合法 TOML: {e}"))?;
    let mut cfg = Rr3SenseConfig::default();
    let section = root.get("rr3-sense");
    // 四段解析同签名：单表循环（装配面少四条重复 `?`，段序即表序）
    let parsers: [Rr3SenseParser; 4] = [rr3_cfg_audio, rr3_cfg_vad, rr3_cfg_doa, rr3_cfg_reflex];
    for parse in parsers {
        parse(section, &mut cfg)?;
    }
    caps::rr3_sense_cfg_check(&cfg)?;
    Ok(cfg)
}

/// `[rr3-sense.audio]` 段（缺段回落默认；frame_ms=0 收敛 20ms 留痕）。
fn rr3_cfg_audio(section: Option<&toml::Value>, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    let Some(audio) = section.and_then(|s| s.get("audio")) else {
        return Ok(());
    };
    let (rate, ch, fms) = rr3_audio_raw(audio, cfg)?;
    // 0.0.5 批I S-1：frame_ms < 1（u64 域即 0）无节拍意义（0 帧 → read 空
    // → 全速刷总线），收敛到登记默认 20ms 并留痕——半有效的配置比报错更隐蔽
    let fms = rr3_frame_ms(fms);
    (cfg.audio.sample_rate, cfg.audio.channels) = rr3_audio_take(rate, ch)?;
    cfg.audio.frame_ms = fms;
    Ok(())
}

/// frame_ms 收敛：0 无节拍意义，折登记默认 20ms 并留痕。
fn rr3_frame_ms(fms: u64) -> u64 {
    if fms < 1 {
        eprintln!("config [rr3-sense.audio] frame_ms={fms} 无节拍意义，收敛 20ms");
        return 20;
    }
    fms
}

/// `[rr3-sense.audio]` 三键读取（缺键保留现值，u64 域中转）。
fn rr3_audio_raw(audio: &toml::Value, cfg: &Rr3SenseConfig) -> Result<(u64, u64, u64), String> {
    let mut rate = cfg.audio.sample_rate as u64;
    let mut ch = cfg.audio.channels as u64;
    let mut fms = cfg.audio.frame_ms;
    rr3_cfg_u64(audio, "sample_rate", &mut rate)?;
    rr3_cfg_u64(audio, "channels", &mut ch)?;
    rr3_cfg_u64(audio, "frame_ms", &mut fms)?;
    Ok((rate, ch, fms))
}

/// 采样率/声道收窄到装配域（越界逐键点名）。
fn rr3_audio_take(rate: u64, ch: u64) -> Result<(u32, u8), String> {
    let sample_rate =
        u32::try_from(rate).map_err(|_| format!("[rr3-sense.audio] sample_rate 越界: {rate}"))?;
    let channels =
        u8::try_from(ch).map_err(|_| format!("[rr3-sense.audio] channels 越界: {ch}"))?;
    Ok((sample_rate, channels))
}

/// `[rr3-sense.vad]` 段（缺段回落默认）。
fn rr3_cfg_vad(section: Option<&toml::Value>, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    let Some(vad) = section.and_then(|s| s.get("vad")) else {
        return Ok(());
    };
    rr3_cfg_i64(vad, "rms_start", &mut cfg.vad.rms_start)?;
    // 收尾阈值缺省跟随起音（无滞回，兼容旧配置）；显式给出才覆盖。
    cfg.vad.rms_tail = cfg.vad.rms_start;
    rr3_cfg_i64(vad, "rms_tail", &mut cfg.vad.rms_tail)?;
    rr3_cfg_u64(vad, "silence_tail_ms", &mut cfg.vad.silence_tail_ms)?;
    rr3_cfg_u64(vad, "min_speech_ms", &mut cfg.vad.min_speech_ms)?;
    let mut tune = Rr3VadTune {
        start_q8: 384,
        tail_q8: 320,
        start_min: 300,
        start_max: 4000,
        tail_min: 200,
    };
    let mut on = false;
    rr3_cfg_bool(vad, "tune", &mut on)?;
    if on {
        rr3_cfg_tune_fields(vad, &mut tune)?;
        cfg.vad_tune = Some(tune);
    }
    Ok(())
}

/// 自适应阈值五键（批839）：单表循环带范围判据——Q8 倍率 1..=4096（0 会把
/// 阈值压成 0，底噪一起音就永远有声），上下界在 i16 采样域；上下界次序由
/// 机制侧 [`rr3_audio_mech::rr3_vad_tune`] 归一（上界不低于下界），不在装配面
/// 重复判。
fn rr3_cfg_tune_fields(vad: &toml::Value, t: &mut Rr3VadTune) -> Result<(), String> {
    for (key, slot, lo, hi) in [
        ("tune_start_q8", &mut t.start_q8, 1, 4096),
        ("tune_tail_q8", &mut t.tail_q8, 1, 4096),
        ("tune_start_min", &mut t.start_min, 1, 32767),
        ("tune_start_max", &mut t.start_max, 1, 32767),
        ("tune_tail_min", &mut t.tail_min, 0, 32767),
    ] {
        rr3_cfg_i64(vad, key, slot)?;
        if !(lo..=hi).contains(slot) {
            return Err(format!(
                "[rr3-sense.vad] {key} 须在 {lo}..={hi}，收到 {slot}"
            ));
        }
    }
    Ok(())
}

/// `[rr3-sense.doa]` 段（S-5 + B批 b3b：缺段回落默认；异常值显式报错，
/// window_ms=0 无窗意义收敛默认留痕——与 audio.frame_ms 同一口径）。
fn rr3_cfg_doa(section: Option<&toml::Value>, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    let Some(doa) = section.and_then(|s| s.get("doa")) else {
        return Ok(());
    };
    cfg.doa.bin_threshold_deg = rr3_doa_deg(doa, cfg.doa.bin_threshold_deg)?;
    cfg.doa.window_ms = rr3_doa_window(doa, cfg.doa.window_ms)?;
    cfg.doa.window_rms_min = rr3_doa_rms(doa, cfg.doa.window_rms_min)?;
    cfg.doa.mic_baseline_mm = rr3_doa_base(doa, cfg.doa.mic_baseline_mm)?;
    Ok(())
}

/// 判向角阈值键（i64 中转后收 i32 域，越界点名）。
fn rr3_doa_deg(doa: &toml::Value, cur: i32) -> Result<i32, String> {
    let mut t = cur as i64;
    rr3_cfg_i64(doa, "bin_threshold_deg", &mut t)?;
    i32::try_from(t).map_err(|_| format!("[rr3-sense.doa] bin_threshold_deg 越界: {t}"))
}

/// 判向窗长键（0 无窗意义收敛 1000ms 留痕）。
fn rr3_doa_window(doa: &toml::Value, cur: u64) -> Result<u64, String> {
    let mut ms = cur;
    rr3_cfg_u64(doa, "window_ms", &mut ms)?;
    Ok(rr3_doa_window_fold(ms))
}

/// 窗长 0 无窗意义：折 1000ms 并留痕。
fn rr3_doa_window_fold(ms: u64) -> u64 {
    if ms < 1 {
        eprintln!(
            "config [rr3-sense.doa] window_ms={} 无窗意义，收敛 1000ms",
            ms
        );
        return 1000;
    }
    ms
}

/// 判向窗 RMS 门限键（i16 采样域）。
fn rr3_doa_rms(doa: &toml::Value, cur: i64) -> Result<i64, String> {
    let mut wrm = cur;
    rr3_cfg_i64(doa, "window_rms_min", &mut wrm)?;
    rr3_rms_cap(wrm)?;
    Ok(wrm)
}

/// RMS 门限值域（i16 采样域 0..=32767）。
fn rr3_rms_cap(wrm: i64) -> Result<(), String> {
    if !(0..=32767).contains(&wrm) {
        return Err(format!(
            "[rr3-sense.doa] window_rms_min 须在 0..=32767，收到 {wrm}"
        ));
    }
    Ok(())
}

/// 麦间距键（0 无几何可判向；u64 中转后收 u32 域）。
fn rr3_doa_base(doa: &toml::Value, cur: u32) -> Result<u32, String> {
    let mut mm = cur as u64;
    rr3_cfg_u64(doa, "mic_baseline_mm", &mut mm)?;
    if mm == 0 {
        return Err("[rr3-sense.doa] mic_baseline_mm=0 无几何可判向".to_string());
    }
    rr3_base_u32(mm)
}

/// 麦间距收窄到 u32 域（越界点名）。
fn rr3_base_u32(mm: u64) -> Result<u32, String> {
    u32::try_from(mm).map_err(|_| format!("[rr3-sense.doa] mic_baseline_mm 越界: {mm}"))
}

/// `[rr3-sense.reflex]` 段（B批 b2：缺键回落默认，enable 缺省 false）。
fn rr3_cfg_reflex(section: Option<&toml::Value>, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    let Some(reflex) = section.and_then(|s| s.get("reflex")) else {
        return Ok(());
    };
    rr3_cfg_bool(reflex, "enable", &mut cfg.reflex.enable)?;
    cfg.reflex.deadband_deg = rr3_reflex_deg(reflex, "deadband_deg", cfg.reflex.deadband_deg)?;
    rr3_reflex_gate_ms(reflex, cfg)?;
    // 0.0.8 批"转完点头"：策略三键（缺键回落默认；nod_deg 缺省 0 = 手势关，
    // 与旧版逐点等价）。行程不在此预钳——板侧 fail-closed 是唯一裁决面。
    rr3_cfg_nod(reflex, cfg)
}

/// 点头策略三键（nod_deg 缺省 0 = 手势关）。
fn rr3_cfg_nod(reflex: &toml::Value, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    cfg.reflex.nod_deg = rr3_reflex_deg(reflex, "nod_deg", cfg.reflex.nod_deg)?;
    rr3_reflex_nod_ms(reflex, cfg)
}

/// deadband_deg/nod_deg 同形角度键（缺键保留现值，越 i32 点名）。
fn rr3_reflex_deg(reflex: &toml::Value, key: &str, cur: i32) -> Result<i32, String> {
    let mut raw = cur as i64;
    rr3_cfg_i64(reflex, key, &mut raw)?;
    i32::try_from(raw).map_err(|_| format!("[rr3-sense.reflex] {key} 越界: {raw}"))
}

/// 门控两时间键（tail/gap，缺键保留现值）。
fn rr3_reflex_gate_ms(reflex: &toml::Value, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    rr3_cfg_u64(reflex, "gate_tail_ms", &mut cfg.reflex.gate_tail_ms)?;
    rr3_cfg_u64(reflex, "gate_gap_ms", &mut cfg.reflex.gate_gap_ms)?;
    Ok(())
}

/// 点头两时间键（delay/hold，缺键保留现值）。
fn rr3_reflex_nod_ms(reflex: &toml::Value, cfg: &mut Rr3SenseConfig) -> Result<(), String> {
    rr3_cfg_u64(reflex, "nod_delay_ms", &mut cfg.reflex.nod_delay_ms)?;
    rr3_cfg_u64(reflex, "nod_hold_ms", &mut cfg.reflex.nod_hold_ms)?;
    Ok(())
}

/// 可选配置项落槽：键缺省不动（回落调用方默认），类型错按 `what` 点名拒。
fn rr3_cfg_slot<T>(
    table: &toml::Value,
    key: &str,
    slot: &mut T,
    pick: impl Fn(&toml::Value) -> Option<T>,
    what: &str,
) -> Result<(), String> {
    match table.get(key) {
        None => Ok(()),
        Some(v) => {
            *slot = pick(v).ok_or_else(|| format!("配置项 {key} 须为{what}，收到 {v}"))?;
            Ok(())
        }
    }
}

fn rr3_cfg_u64(table: &toml::Value, key: &str, slot: &mut u64) -> Result<(), String> {
    rr3_cfg_slot(
        table,
        key,
        slot,
        |v| v.as_integer().and_then(|i| u64::try_from(i).ok()),
        "非负整数",
    )
}

fn rr3_cfg_i64(table: &toml::Value, key: &str, slot: &mut i64) -> Result<(), String> {
    rr3_cfg_slot(table, key, slot, toml::Value::as_integer, "整数")
}

fn rr3_cfg_bool(table: &toml::Value, key: &str, slot: &mut bool) -> Result<(), String> {
    rr3_cfg_slot(table, key, slot, toml::Value::as_bool, "布尔值")
}

#[cfg(test)]
mod tests;
