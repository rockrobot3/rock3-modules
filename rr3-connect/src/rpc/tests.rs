// SPDX-License-Identifier: Apache-2.0
//! rpc 协议层单测（自同名内联模块原样抽出，判据不变）：载荷组装与参数下钻
//! 形状、配网 handler 编排（sim 链路 + sim 存储）与 fail-closed 语义。

use super::*;
use rr_hal_api::Rr3SsidText;

fn st(up: bool) -> Rr3LinkState {
    Rr3LinkState {
        up,
        ssid: up.then(|| Rr3SsidText::rr3_ssid_text_new("rock-sim")),
        rssi_dbm: up.then_some(-50),
    }
}

// ── 载荷组装与下钻用例（自原 composite.rs 随载荷面迁入：件测"输入→结构体/
// 判定"，承载层测"输入→字节"）──

/// net/link 事件体逐字对齐契约：seq 自计数、断链时 ssid/rssi 必为 null
/// （§9 红线：up=false 不许从死链读身份）、0.0.4 批D append 的 mode 随流
#[test]
fn link_full_own_seq() {
    let v = rr3_link_body(3, &st(true), "station");
    assert_eq!(v["seq"], 3);
    assert_eq!(v["up"], true);
    assert_eq!(v["ssid"], "rock-sim");
    assert_eq!(v["rssi_dbm"], -50);
    assert_eq!(v["mode"], "station", "0.0.4 批D append：mode 随流发布");
    let v = rr3_link_body(4, &st(false), "ap");
    assert_eq!(v["up"], false);
    assert_eq!(v["mode"], "ap");
    assert!(
        v["ssid"].is_null() && v["rssi_dbm"].is_null(),
        "断链时 ssid/rssi 必须是 null（设备面已抹掉）: {v}"
    );
}

/// wifi/connect 参数裁决（legacy 语义）：合法放行；缺 ssid / 空 ssid /
/// 缺 pass / 密码短于下限 全部点名拒，"密码至少 8 位"是 legacy 原词。
/// 等号下限是边界（§8 打折过的边界用例，本批补上）；下限数据化（批N4 件五
/// N-11①）：传 8 = legacy 档，传 6 = 现场放宽档，文案数字随值走
#[test]
fn wifi_args_semantics() {
    let (ssid, pass) =
        rr3_wifi_conn_args(&json!({"ssid": " home ", "pass": "password8"}), 8).unwrap();
    assert_eq!(
        (ssid.as_str(), pass.as_str()),
        ("home", "password8"),
        "ssid 去首尾空白"
    );
    let (ssid, _) = rr3_wifi_conn_args(&json!({"ssid": "home", "pass": "12345678"}), 8).unwrap();
    assert_eq!(ssid, "home", "恰好 8 位放行（等号边界）");
    let e = rr3_wifi_conn_args(&json!({"pass": "password8"}), 8).unwrap_err();
    assert!(e.contains("ssid"), "缺 ssid 点名: {e}");
    let e = rr3_wifi_conn_args(&json!({"ssid": "  ", "pass": "password8"}), 8).unwrap_err();
    assert!(e.contains("ssid"), "空 ssid 点名: {e}");
    let e = rr3_wifi_conn_args(&json!({"ssid": "home"}), 8).unwrap_err();
    assert!(e.contains("8 位"), "缺 pass 点名: {e}");
    let e = rr3_wifi_conn_args(&json!({"ssid": "home", "pass": "short"}), 8).unwrap_err();
    assert!(
        e.contains("密码至少 8 位"),
        "短密码点名（legacy 原词）: {e}"
    );
    // 现场放宽档：下限 6 时 7 位密码放行、6 位等号放行、文案数字跟值
    let (ssid, _) = rr3_wifi_conn_args(&json!({"ssid": "home", "pass": "1234567"}), 6).unwrap();
    assert_eq!(ssid, "home", "放宽档 7 位放行");
    let (ssid, _) = rr3_wifi_conn_args(&json!({"ssid": "home", "pass": "123456"}), 6).unwrap();
    assert_eq!(ssid, "home", "放宽档等号 6 位放行");
    let e = rr3_wifi_conn_args(&json!({"ssid": "home", "pass": "12345"}), 6).unwrap_err();
    assert!(e.contains("密码至少 6 位"), "文案数字随下限走: {e}");
}

/// wifi/scan|forget 无参裁决 + 结果形状：sim 诚实标注、items 三行、
/// 元素三字段（legacy panel.c h_scan 形状）；forget 回执 ap。
#[test]
fn wifi_scan_shapes() {
    assert_eq!(rr3_wifi_scan_args(&Value::Null), Ok(()));
    assert_eq!(rr3_wifi_scan_args(&json!({})), Ok(()));
    assert!(
        rr3_wifi_scan_args(&json!({"n": 5})).is_err(),
        "多余字段点名拒"
    );
    assert_eq!(rr3_wifi_forget_args(&json!({})), Ok(()));
    assert!(rr3_wifi_forget_args(&json!({"x": 1})).is_err());

    let v = rr3_wifi_scan_result();
    assert_eq!(v["backend"], "sim", "sim 后端诚实标注");
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    for it in items {
        assert!(it.get("ssid").and_then(Value::as_str).is_some());
        assert!(it.get("rssi").and_then(Value::as_i64).is_some());
        assert!(it.get("auth").and_then(Value::as_bool).is_some());
    }
    assert_eq!(rr3_wifi_forget_res()["mode"], "ap");
}

/// wifi/scan 后端闸（批431）：只有 sim 后端给模拟列表；其余后端必须 fail-closed
/// 点名"未接真扫描"，不拿假列表冒充板上扫描结果。
#[test]
fn wifi_scan_backend_gate() {
    let v = rr3_handle_wifi_scan(&json!({}), "sim").expect("sim 后端放行");
    assert_eq!(v["backend"], "sim");
    let e = rr3_handle_wifi_scan(&json!({}), "linux").expect_err("非 sim 必须拒");
    assert!(
        e.contains("linux") && e.contains("P4"),
        "点名后端与待办: {e}"
    );
    assert!(e.contains("冒充"), "文案须说清不给假列表: {e}");
}

/// wifi/connect 结果：connected 如实透传链路读数（不 fake"连上了"），
/// mode 恒 station、ssid 回显。
#[test]
fn wifi_link_honestly() {
    let v = rr3_wifi_conn_result(&st(true), "home");
    assert_eq!(v["ok"], true);
    assert_eq!(v["connected"], true);
    assert_eq!(v["mode"], "station");
    assert_eq!(v["ssid"], "home");
    let v = rr3_wifi_conn_result(&st(false), "home");
    assert_eq!(v["connected"], false, "链路 down 时 connected 如实 false");
}

// ── MC-6 配网凭据持久化：handler 编排（sim 链路 + sim 存储）──

/// connect 回执取"动作后"读数（批432）：动作前恒 down 的链路在存储写入（=真连接）
/// 后转 up，回执必须报 connected=true——拿动作前读数会让客户端看到"连之前"的假结论。
#[test]
fn connect_receipt_after_action() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct FlipLink<'a> {
        up: &'a AtomicBool,
    }
    impl Rr3Link for FlipLink<'_> {
        fn state(&self) -> Result<Rr3LinkState, rr_hal_api::Rr3HalError> {
            Ok(Rr3LinkState {
                up: self.up.load(Ordering::SeqCst),
                ssid: None,
                rssi_dbm: None,
            })
        }
    }
    struct FlipStore<'a> {
        up: &'a AtomicBool,
    }
    impl Rr3WifiStore for FlipStore<'_> {
        fn rr3_wifi_connect(
            &self,
            _ssid: &str,
            _pass: &str,
        ) -> Result<(), rr_hal_api::Rr3HalError> {
            self.up.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn rr3_wifi_forget(&self) -> Result<(), rr_hal_api::Rr3HalError> {
            self.up.store(false, Ordering::SeqCst);
            Ok(())
        }
        fn rr3_wifi_ssid(
            &self,
        ) -> Result<Option<rr_hal_api::Rr3SsidText>, rr_hal_api::Rr3HalError> {
            Ok(None)
        }
    }

    let up = AtomicBool::new(false);
    let dev = FlipLink { up: &up };
    let store = FlipStore { up: &up };
    let mut prov = wifi::Rr3Provision::rr3_provision_new();
    let v = rr3_wifi_connect(
        &dev,
        &store,
        &mut prov,
        &json!({"ssid": "home", "pass": "password8"}),
        8,
    )
    .unwrap();
    assert_eq!(v["connected"], true, "回执须取动作后的读数");
    assert_eq!(v["mode"], "station");
}

/// connect 先落后端再转态、forget 真删后端——handler 编排两腿与状态机
/// 同向；"重启仍在册"的承载半边在 rr-hal::provision_store 用例钉（本处只
/// 钉编排顺序与状态机同向）。
#[test]
fn connect_together() {
    let dev = rr_hal::sim::Rr3SimLink::rr3_sim_link_new(true, "rock-sim", -50);
    let store = rr_hal::provision_store::Rr3SimWifiStore::default();
    let mut prov = wifi::Rr3Provision::rr3_provision_new();

    let v = rr3_wifi_connect(
        &dev,
        &store,
        &mut prov,
        &json!({"ssid": "home", "pass": "password8"}),
        8,
    )
    .unwrap();
    assert_eq!(v["mode"], "station");
    assert_eq!(prov.rr3_provision_mode(), "station", "状态机随存储同向转");
    assert_eq!(
        store
            .rr3_wifi_ssid()
            .unwrap()
            .map(|s| s.rr3_ssid_text_as_str().to_string()),
        Some("home".to_string()),
        "凭据已落后端"
    );

    let v = rr3_wifi_forget(&store, &mut prov, &json!({})).unwrap();
    assert_eq!(v["mode"], "ap");
    assert_eq!(prov.rr3_provision_mode(), "ap");
    assert!(
        store.rr3_wifi_ssid().unwrap().is_none(),
        "forget 后端配置真删"
    );
}

/// fail-closed：存储失败时状态机**不动**、错误点名——不许"存储没成功却
/// 当作配上网了"（存储是持久化真值，状态机跟着它走）。
#[test]
fn store_fail_untouched() {
    struct Rr3FailingStore;
    impl Rr3WifiStore for Rr3FailingStore {
        fn rr3_wifi_connect(
            &self,
            _ssid: &str,
            _pass: &str,
        ) -> Result<(), rr_hal_api::Rr3HalError> {
            Err(rr_hal_api::Rr3HalError::Unsupported("test/failing-store"))
        }
        fn rr3_wifi_forget(&self) -> Result<(), rr_hal_api::Rr3HalError> {
            Err(rr_hal_api::Rr3HalError::Unsupported("test/failing-store"))
        }
        fn rr3_wifi_ssid(
            &self,
        ) -> Result<Option<rr_hal_api::Rr3SsidText>, rr_hal_api::Rr3HalError> {
            Err(rr_hal_api::Rr3HalError::Unsupported("test/failing-store"))
        }
    }
    let dev = rr_hal::sim::Rr3SimLink::rr3_sim_link_new(true, "rock-sim", -50);
    let store = Rr3FailingStore;
    let mut prov = wifi::Rr3Provision::rr3_provision_new();

    let e = rr3_wifi_connect(
        &dev,
        &store,
        &mut prov,
        &json!({"ssid": "home", "pass": "password8"}),
        8,
    )
    .unwrap_err();
    assert!(e.contains("凭据持久化失败"), "存储失败点名: {e}");
    assert_eq!(
        prov.rr3_provision_mode(),
        "ap",
        "存储没成功，状态机不许转 station（fail-closed）"
    );

    let e = rr3_wifi_forget(&store, &mut prov, &json!({})).unwrap_err();
    assert!(e.contains("凭据删除失败"), "删除失败点名: {e}");
}
