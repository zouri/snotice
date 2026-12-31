use super::*;

fn service() -> Service {
    Service::new(38761, rules("127.0.0.1,10.23.0.0/16,::1").unwrap())
}

#[test]
fn http_log_details() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let s = Arc::new(service());
            let peer = "127.0.0.1:63606".parse().unwrap();
            let req = Request::get("/probe?token=secret")
                .header("Origin", "https://example.org")
                .header("User-Agent", "test-agent")
                .body(axum::body::Body::empty())
                .unwrap();
            let (reply, entry) = logged_dispatch(s.clone(), peer, req).await;
            assert_eq!(reply.status(), 403);
            let row = json!(entry);
            assert_eq!(row["path"], "/other");
            assert_eq!(
                row["http"],
                json!({
                    "path": "/probe",
                    "origin": "https://example.org",
                    "user_agent": "test-agent",
                    "reason": "Origin not allowed."
                })
            );
            assert!(!row.to_string().contains("secret"));
            for (uri, status, reason) in [
                ("/probe", 404, Some("Endpoint not found")),
                ("/api/status", 200, None),
            ] {
                let req = Request::get(uri).body(axum::body::Body::empty()).unwrap();
                let (_, entry) = logged_dispatch(s.clone(), peer, req).await;
                assert_eq!(entry.code, status);
                let http = entry.http.unwrap();
                assert_eq!(http.reason.as_deref(), reason);
                assert!(http.origin.is_none() && http.user_agent.is_none());
            }
        });
}

#[test]
fn hook_access_and_validation() {
    let mut s = service();
    s.config["hooks"] = json!([{"id":"build","type":0,"enabled":true,"fields":[["name","demo",true]]},
        {"id":"off","type":0,"enabled":false}]);
    assert!(s.snapshot().get("hooks").is_none());
    let s = Arc::new(s);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            for method in [Method::POST, Method::OPTIONS] {
                let req = Request::builder()
                    .method(method)
                    .uri("/api/notify")
                    .body(axum::body::Body::from("{}"))
                    .unwrap();
                assert_eq!(
                    dispatch(s.clone(), "127.0.0.1:1234".parse().unwrap(), req)
                        .await
                        .status(),
                    404
                );
            }
            for (id, ip, expected) in [
                ("build", "127.0.0.1", 400),
                ("other", "127.0.0.1", 404),
                ("off", "127.0.0.1", 409),
                ("build", "10.1.1.1", 403),
            ] {
                let req = Request::post(format!("/api/hooks/{id}"))
                    .body(axum::body::Body::from("{}"))
                    .unwrap();
                assert_eq!(
                    dispatch(s.clone(), format!("{ip}:1234").parse().unwrap(), req)
                        .await
                        .status(),
                    expected
                );
            }
        })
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
fn payload_defaults_and_normalization() {
    let config = service().config;
    let n = |input| notification::normalize(&input, &config).unwrap();
    assert!(notification::normalize(&json!({"title":"T","body":"ignored"}), &config).is_err());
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
fn preferences_reach_overlay_and_sound() {
    let mut cfg = service().config;
    cfg["defaultBarrageFontSize"] = json!(36);
    cfg["barrageOpacity"] = json!(0.7);
    cfg["soundName"] = json!("Ping");
    cfg["soundVolume"] = json!(0.25);
    let n = notification::normalize(&json!({"title":"test","category":"barrage"}), &cfg).unwrap();
    assert_eq!(n["barrageFontSize"], 36);
    assert_eq!(n["barrageOpacity"], 0.7);
    let n = notification::normalize(&json!({"title":"test","message":"ok"}), &cfg).unwrap();
    assert_eq!(n["soundName"], "Ping");
    assert_eq!(n["soundVolume"], 0.25);
}

#[test]
fn master_switch_blocks_all_delivery() {
    let mut s = service();
    s.config["showNotifications"] = json!(false);
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            for input in [
                json!({"title":"test","message":"ok"}),
                json!({"title":"test","category":"barrage"}),
                json!({"title":"test","category":"flash_edge"}),
            ] {
                assert_eq!(s.notify(&input).await.0, 403);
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

#[test]
fn wayland_mcp_schema_and_status_agree_with_preflight() {
    use crate::platform::Desktop;
    let s = Service::for_desktop(38761, vec![], Desktop::Wayland);
    let caps = &s.status()["capabilities"];
    assert_eq!(caps["session"], "wayland");
    assert_eq!(caps["effectIds"], json!([0, 4]));
    assert_eq!(caps["globalShortcuts"], false);
    assert_eq!(caps["overlays"], false);
    assert_eq!(caps["loginStartup"], true);
    assert_eq!(caps["notificationDuration"], false);
    assert_eq!(caps["reducedMotionSource"], "none");
    let schema = &s.tools[0]["inputSchema"];
    assert_eq!(schema["required"], json!(["title", "message"]));
    assert!(schema["properties"].get("category").is_none());
    assert!(schema["properties"].get("edgeStyle").is_none());
    let x11 = Service::for_desktop(38761, vec![], Desktop::X11);
    assert!(x11.tools[0]["inputSchema"]["properties"]["category"].is_object());
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    rt.block_on(async {
        let status = s
            .rpc(&json!({"method":"tools/call","id":1,"params":{"name":"snotice_get_status"}}))
            .await
            .unwrap();
        assert_eq!(
            status["result"]["structuredContent"]["body"]["capabilities"],
            *caps
        );
        let _busy = s.pending.try_acquire_many(16).unwrap();
        assert_eq!(
            s.notify(&json!({"title":"test","category":"flash_full"}))
                .await
                .0,
            501
        );
        assert_eq!(
            s.notify(&json!({"title":"test","message":"body"})).await.0,
            503
        );
    });
}
