use super::*;

fn service() -> Service {
    Service::new(8642, rules("127.0.0.1,10.23.0.0/16,::1").unwrap())
}

#[test]
fn addresses_and_prefixes_fail_closed() {
    let service = service();
    for (s, expected) in [
        ("127.0.0.1", true),
        ("127.0.0.2", false),
        ("10.23.255.255", true),
        ("10.24.0.0", false),
        ("::1", true),
        ("::2", false),
    ] {
        let ip = s.parse::<IpAddr>().unwrap();
        assert_eq!(
            service.allowed.iter().any(|net| net.contains(&ip)),
            expected
        );
    }
    for value in ["", "10.0.0.1/33", "127.0.0.1,", "::1,invalid"] {
        assert!(rules(value).is_err());
    }
}

#[test]
fn payload_defaults_aliases_and_normalization() {
    let config = service().config;
    let n = |input| notification::normalize(&input, &config).unwrap();
    assert_eq!(n(json!({"title":"T","body":"legacy"}))["message"], "legacy");
    assert_eq!(
        n(json!({"title":"T","body":"legacy","message":"new"}))["message"],
        "new"
    );
    let edge =
        n(json!({"category":" FLASH_EDGE ","title":"T","edgeWidth":"14.5","flashDuration":"321"}));
    assert_eq!(edge["flashDuration"], 321);
    assert_eq!(edge["edgeRepeat"], 2);
    assert_eq!(edge["edgeWidth"], 14.5);
    let barrage = n(json!({"category":"barrage","title":"fallback"}));
    assert_eq!(barrage["message"], "fallback");
    assert_eq!(barrage["barrageLane"], "top");
    assert_eq!(barrage["barrageDuration"], 6000);
}

#[test]
fn rejects_incompatible_options() {
    for p in [
        json!({"title":"T"}),
        json!({"message":"x"}),
        json!({"title":"T","category":"other","message":"x"}),
        json!({"title":"T","priority":"urgent","message":"x"}),
        json!({"title":"T","category":"flash_full","edgeWidth":1}),
        json!({"title":"T","category":"flash_edge","edgeOpacity":1.1}),
        json!({"title":"T","category":"flash_edge","barrageSpeed":50}),
        json!({"title":"T","category":"barrage","barrageLane":"left"}),
        json!({"title":"T","category":"barrage","barrageRepeat":9}),
    ] {
        assert!(
            notification::normalize(&p, &service().config).is_err(),
            "{p}"
        );
    }
}

#[test]
fn mcp_errors_and_notifications() {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async{
        let s=service();
        for (msg,code) in [
            (json!({}),-32600),
            (json!({"method":"tools/list"}),-32600),
            (json!({"method":"tools/call","id":"x","params":{"name":"x"}}),-32601),
            (json!({"method":"tools/call","id":"x","params":{"name":"x","arguments":[]}}),-32602)
        ]{
            let reply=s.rpc(&msg).await.unwrap();
            assert_eq!(reply["id"],msg["id"]);
            assert_eq!(reply["error"]["code"],code);
        }
        assert!(s.rpc(&json!({"method":"ping"})).await.is_none());
        let m=s.rpc(&json!({"method":"tools/call","id":2,"params":{"name":"snotice_send_notification"}})).await.unwrap();
        assert_eq!(m["result"]["isError"],true);
        assert_eq!(m["result"]["structuredContent"]["status"],400);
    });
}

#[test]
fn disabled_effects_are_rejected_before_delivery() {
    let mut s = service();
    s.config["showFlash"] = json!(false);
    s.config["showBarrage"] = json!(false);
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            for category in ["flash_edge", "flash_full", "barrage"] {
                assert_eq!(
                    s.notify(&json!({"title":"x","category":category})).await.0,
                    403
                );
            }
        });
}

#[test]
fn overlay_selection_and_validation() {
    let mut cfg = service().config;
    cfg["display"] = json!("cursor");
    cfg["defaultEdgeStyle"] = json!("pulse");
    let base = json!({"category":"flash_edge","title":"test"});
    let n = notification::normalize(&base, &cfg).unwrap();
    assert_eq!(n["display"], "cursor");
    assert_eq!(n["edgeStyle"], "pulse");
    for style in crate::prefs::STYLES {
        for display in crate::prefs::DISPLAYS {
            let n=notification::normalize(&json!({"category":"flash_edge","title":"test","edgeStyle":style,"display":display}),&cfg).unwrap();
            assert_eq!(n["display"], display);
            assert_eq!(n["edgeStyle"], style);
        }
    }
    for invalid in [
        json!({"category":"flash_edge","title":"test","edgeStyle":"unknown"}),
        json!({"category":"flash_full","title":"test","edgeStyle":"dual"}),
        json!({"category":"barrage","title":"test","display":"external"}),
    ] {
        assert!(notification::normalize(&invalid, &cfg).is_err());
    }
}
