// SPDX-License-Identifier: Apache-2.0
//! rr3-interact 接入层（0.0.8 W-A 批4 拆分，ADR-0017 五层表接入层）。
//!
//! 分层（2026-11-30 批406）：`parse` = config schema 四段活值面（player/face/
//! panel/selftest，缺段/缺键回落默认、坏值逐键点名拒 boot）；`probe` = 播放面/
//! 显示面选择与开机探活（打开/探活失败 Err 上抛，模块内唯一持 `rr_hal::backend`
//! 直依的文件，⑨-w 白名单 backend 装配类）。本文件只做门面与再导出——
//! `crate::boot::{…}` 路径不变。
//!
//! config 路径解析（RR3_INTERACT_CONFIG_ENV 覆盖 + manifest 同目录缺省）已随批0
//! 并入 rr3mod `load_config_text` 单点，本层不持有路径段（批N28 单点收口同款）。

mod parse;
mod probe;

pub(crate) use parse::rr3_itact_cfg_parse;
pub use parse::{Rr3FaceCfg, Rr3InteractCfg, Rr3PanelCfg, Rr3PlayerCfg, Rr3SelftestCfg};
pub(crate) use probe::{rr3_interact_probe, Rr3PlayDispDevs};

#[cfg(test)]
mod tests;
