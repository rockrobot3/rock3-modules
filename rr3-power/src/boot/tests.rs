// SPDX-License-Identifier: Apache-2.0
//! boot 配置解析单测（自同名内联模块原样抽出，判据不变）：仓内同形配置
//! 放行、缺段/缺键点名、battery 两线与 rail 阈值倒挂、0 周期钳制。

use super::*;

/// 与仓内 config.toml 同形状的最小配置必须解析成功——漂移当场红
#[test]
fn cfg_parse_repo_shape() {
    let text = r#"
[rr3-power]
log_level = "info"

[rr3-power.battery]
sample_period_ms = 5000
low_voltage_mv = 3300
cutoff_voltage_mv = 3150

[rr3-power.charger]
state_period_ms = 2000

[rr3-power.rail]
up = false
domain = "rail5v"
sample_period_ms = 1000
mild_mv = 4600
severe_mv = 4400
max_age_ms = 0
"#;
    let cfg = rr3_power_cfg_parse(text).unwrap();
    assert_eq!(cfg.battery.sample_period_ms, 5000);
    assert_eq!(cfg.battery.low_voltage_mv, 3300);
    assert_eq!(cfg.battery.cutoff_voltage_mv, 3150);
    assert_eq!(cfg.charger.state_period_ms, 2000);
    // rail 段逐键（批N2 件五）：up=false 全键惰性但显式写，max_age_ms=0 合法
    assert!(!cfg.rail.up);
    assert_eq!(cfg.rail.domain, "rail5v");
    assert_eq!(cfg.rail.sample_period_ms, 1000);
    assert_eq!(cfg.rail.mild_mv, 4600);
    assert_eq!(cfg.rail.severe_mv, 4400);
    assert_eq!(cfg.rail.max_age_ms, 0);
}

#[test]
fn cfg_rej_miss_fields() {
    let e = rr3_power_cfg_parse("[rr3-power]\nlog_level = \"info\"\n").unwrap_err();
    assert!(
        e.contains("[rr3-power.battery]"),
        "缺段点名（battery 先解析）: {e}"
    );
    let e = rr3_power_cfg_parse(
        "[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\n[rr3-power.charger]\nstate_period_ms = 2000\n",
    )
    .unwrap_err();
    assert!(e.contains("cutoff_voltage_mv"), "缺字段点名: {e}");
    // rail 段缺段点名（批N2 件五：段必填）＋缺 up 键点名（全键必填）
    let e = rr3_power_cfg_parse(
        "[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = 2000\n",
    )
    .unwrap_err();
    assert!(e.contains("[rr3-power.rail]"), "rail 缺段点名: {e}");
    let e = rr3_power_cfg_parse(
        "[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = 2000\n[rr3-power.rail]\ndomain = \"rail5v\"\nsample_period_ms = 1000\nmild_mv = 4600\nsevere_mv = 4400\nmax_age_ms = 0\n",
    )
    .unwrap_err();
    assert!(e.contains("缺 up"), "rail 缺 up 键点名: {e}");
    let e = rr3_power_cfg_parse("garbage =\n").unwrap_err();
    assert!(e.contains("TOML"), "坏文本点名: {e}");
    // 批808：键在但类型错不得报"缺"——带原值点名
    let e = rr3_power_cfg_parse(
        "[rr3-power.battery]\nsample_period_ms = \"5000\"\nlow_voltage_mv = 3300\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = 2000\n[rr3-power.rail]\nup = false\ndomain = \"rail5v\"\nsample_period_ms = 1000\nmild_mv = 4600\nsevere_mv = 4400\nmax_age_ms = 0\n",
    )
    .unwrap_err();
    assert!(
        e.contains("sample_period_ms 须为非负整数") && e.contains("5000"),
        "类型错点名原值: {e}"
    );
    // 批809：键在但非布尔/非空串不得报"缺"
    let e = rr3_power_cfg_parse(
        "[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = 2000\n[rr3-power.rail]\nup = \"false\"\ndomain = \"rail5v\"\nsample_period_ms = 1000\nmild_mv = 4600\nsevere_mv = 4400\nmax_age_ms = 0\n",
    )
    .unwrap_err();
    assert!(
        e.contains("up 须布尔") && e.contains("false"),
        "up 类型错点名: {e}"
    );
    let e = rr3_power_cfg_parse(
        "[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = 2000\n[rr3-power.rail]\nup = false\ndomain = 1\nsample_period_ms = 1000\nmild_mv = 4600\nsevere_mv = 4400\nmax_age_ms = 0\n",
    )
    .unwrap_err();
    assert!(e.contains("domain 须非空字符串"), "domain 类型错点名: {e}");
}

/// battery 两线次序（ADR-0027 裁定 1）：cutoff 必须严格 < low。
/// 相等与倒挂都红——关断线不低于禁动线时，"先禁动后切轨"的相序前提不成立。
#[test]
fn batt_must_stay_low() {
    let text = |low: u16, cutoff: u16| {
        format!(
            "[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = {low}\ncutoff_voltage_mv = {cutoff}\n[rr3-power.charger]\nstate_period_ms = 2000\n[rr3-power.rail]\nup = false\ndomain = \"rail5v\"\nsample_period_ms = 1000\nmild_mv = 4600\nsevere_mv = 4400\nmax_age_ms = 0\n"
        )
    };
    let cfg = rr3_power_cfg_parse(&text(3300, 3150)).expect("cutoff < low 合法");
    assert_eq!(cfg.battery.cutoff_voltage_mv, 3150);
    for (low, cutoff) in [(3300u16, 3300u16), (3300, 3400)] {
        let e = rr3_power_cfg_parse(&text(low, cutoff)).expect_err("相等/倒挂必须红");
        assert!(e.contains("阈值倒挂"), "文案须点名阈值倒挂: {e}");
        assert!(e.contains("ADR-0027"), "文案须指向裁定: {e}");
    }
}

/// 阈值倒挂执法（批N2 件五）：severe >= mild 即红——相等也红（Mild 档不可达）。
/// up=false 不豁免：解析路径统一无分支，策略量合法性不看开关。
#[test]
fn cfg_rej_thresholds() {
    let base = "\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = 2000\n[rr3-power.rail]\nup = false\ndomain = \"rail5v\"\nsample_period_ms = 1000\n";
    let e = rr3_power_cfg_parse(
        &format!("[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\n{base}mild_mv = 4400\nsevere_mv = 4400\nmax_age_ms = 0\n"),
    )
    .unwrap_err();
    assert!(e.contains("阈值倒挂"), "相等也红: {e}");
    let e = rr3_power_cfg_parse(
        &format!("[rr3-power.battery]\nsample_period_ms = 5000\nlow_voltage_mv = 3300\n{base}mild_mv = 4400\nsevere_mv = 4500\nmax_age_ms = 0\n"),
    )
    .unwrap_err();
    assert!(e.contains("阈值倒挂"), "severe > mild 红: {e}");
}

/// 钳制留痕（0.0.5 批I P-2；本轮审计抬下限）：0 周期收敛到 100ms 不拒 boot
/// ——采样拍不能自毁，也不能折 1ms 变成 I2C 读数自旋；eprintln 留痕在解析期
/// 打（键名/原值/钳后值），此处钉收敛结果
#[test]
fn cfg_parse_floor() {
    let text = r#"
[rr3-power.battery]
sample_period_ms = 0
low_voltage_mv = 3300
cutoff_voltage_mv = 3150

[rr3-power.charger]
state_period_ms = 0

[rr3-power.rail]
up = false
domain = "rail5v"
sample_period_ms = 0
mild_mv = 4600
severe_mv = 4400
max_age_ms = 0
"#;
    let cfg = rr3_power_cfg_parse(text).unwrap();
    assert_eq!(cfg.battery.sample_period_ms, 100, "0 周期钳到 100ms");
    assert_eq!(cfg.charger.state_period_ms, 100, "0 周期钳到 100ms");
    assert_eq!(cfg.rail.sample_period_ms, 100, "rail 0 周期同钳 100ms");
}

/// 采样周期上界（批785）：三键越 1h 均拒 boot——保护面停更与 `now + period`
/// 溢出 `Instant` 都是配置错；上界本身合法，up=false 不豁免（解析路径无分支）。
#[test]
fn cfg_period_ceiling() {
    let text = |b: u64, c: u64, r: u64| {
        format!(
            "[rr3-power.battery]\nsample_period_ms = {b}\nlow_voltage_mv = 3300\ncutoff_voltage_mv = 3150\n[rr3-power.charger]\nstate_period_ms = {c}\n[rr3-power.rail]\nup = false\ndomain = \"rail5v\"\nsample_period_ms = {r}\nmild_mv = 4600\nsevere_mv = 4400\nmax_age_ms = 0\n"
        )
    };
    let cfg = rr3_power_cfg_parse(&text(3_600_000, 2_000, 1_000)).unwrap();
    assert_eq!(cfg.battery.sample_period_ms, 3_600_000, "上界本身合法");
    for (b, c, r, sect, key) in [
        (
            3_600_001u64,
            2_000u64,
            1_000u64,
            "battery",
            "sample_period_ms",
        ),
        (5_000, 3_600_001, 1_000, "charger", "state_period_ms"),
        (5_000, 2_000, 3_600_001, "rail", "sample_period_ms"),
    ] {
        let e = rr3_power_cfg_parse(&text(b, c, r)).unwrap_err();
        assert!(
            e.contains(sect) && e.contains(key) && e.contains("3600000"),
            "越上界须点名段/键/上界: {e}"
        );
    }
}
