// SPDX-License-Identifier: Apache-2.0
//! 播放面/显示面选择与开机探活（自 `boot.rs` 抽出，判据不变）：打开/探活失败
//! Err 上抛——fail-closed 显式回错，不静默带病常驻。本文件是模块内唯一持有
//! `rr_hal::backend` 直依的文件（⑨-w 白名单 backend 装配类）。

use rr_hal::backend::{
    rr3_backend_resolve, rr3_hal_audio_sink, rr3_hal_display, RR3_BACKEND_PLACEHOLDER,
};
use rr_hal_api::{Rr3AudioSink, Rr3Display, RR3_AUDIO_CFG_16K_MONO16};

/// 播放面 + 显示面句柄对（探活返回的观测面句柄）
pub(crate) type Rr3PlayDispDevs = (Box<dyn Rr3AudioSink>, Box<dyn Rr3Display>);

/// 播放面 + 显示面选择与开机探活编排：[`rr3_hal_audio_sink`] 选择＋ open 探活
/// （打开失败 Err 上抛）＋「播放面就绪」回显 → [`rr3_hal_display`] 选择＋ frame()
/// 探活（失败 Err，R11③ 显式回错不静默退化——真件档板显式 linux 时 MAX7219
/// 后端未实装，探活 exit(1) 是预期语义）＋「显示面就绪」回显。返回两元句柄，
/// backend 名回显后丢弃（回显已尽的观测面不随行）。
pub(crate) fn rr3_interact_probe() -> Result<Rr3PlayDispDevs, String> {
    let (mut sink, backend) = rr3_hal_audio_sink();
    sink.open(RR3_AUDIO_CFG_16K_MONO16)
        .map_err(|e| format!("打开播放面({backend})失败: {e}"))?;
    eprintln!("播放面就绪: backend={backend} rate=16000 ch=1");

    // 显示面选择 + 开机探活：读回当前帧，Unsupported 即致命——sim 档走虚拟点阵
    // 内存记录，主循环出帧全链可见
    let (display, display_backend) = rr3_hal_display();
    display
        .frame()
        .map_err(|e| format!("显示面探活失败({display_backend}): {e}"))?;
    eprintln!("显示面就绪: backend={display_backend} 8x8");
    // 面选择摘要（可定位一行）：全局 hal 档 + 播放/显示两面后端 + 承载形状
    eprintln!(
        "面选择: hal={} sink={backend} display={display_backend} shape=16000Hz/1ch/8x8",
        rr3_backend_resolve().unwrap_or(RR3_BACKEND_PLACEHOLDER)
    );
    Ok((sink, display))
}
