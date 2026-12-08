// SPDX-License-Identifier: Apache-2.0
//! # rr3-sdk —— 对外 SDK 门面（ADR-0032 P7 / ADR-0034 裁定 2）
//!
//! 本 crate 只做重导出，不立第二份实现：依赖面只有 [`rr3mod`]（模块公共骨架）
//! 与 [`rr_hal_api`]（能力面契约）。外部消费者拿到的能力面与模块自用的一致，
//! 不经过实现 crate（rr-hal / rr-bus / rrd）。
#![forbid(unsafe_code)]

pub use rr3mod;
pub use rr_hal_api;

#[cfg(test)]
mod tests {
    /// 门面两面都必须可达：骨架常量与能力面错型都能从 `rr3_sdk` 直接取到。
    #[test]
    fn both_faces_are_reexported() {
        assert_eq!(rr3mod::RR3_MANIFEST_ENV, "RR3_MANIFEST");
        let _ = core::mem::size_of::<rr_hal_api::Rr3HalError>();
    }
}
