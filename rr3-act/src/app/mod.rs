// SPDX-License-Identifier: Apache-2.0
//! 应用段：启动装配与会话编排。依赖 domain；出站细节经 ports 的契约面使用。

pub(crate) mod boot;
pub(crate) mod dispatch;
