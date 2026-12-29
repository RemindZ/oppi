//! Exercise the real credential, transport, resume and tool path with loopback-only peers.
use super::*;

fn frame(kind: &str, payload: Value) -> Vec<u8> {
    let mut headers = vec![];
    for (key, value) in [
        (":message-type", "event"),
        (":event-type", kind),
        (":content-type", "application/json"),
    ] {
        headers.push(key.len() as u8);
        headers.extend(key.as_bytes());
        headers.push(7);
        headers.extend((value.len() as u16).to_be_bytes());
        headers.extend(value.as_bytes());
    }
    let bytes = serde_json::to_vec(&payload).unwrap();
    let mut result = ((headers.len() + bytes.len() + 16) as u32)
        .to_be_bytes()
        .to_vec();
    result.extend((headers.len() as u32).to_be_bytes());
    result.extend(crc32fast::hash(&result).to_be_bytes());
    result.extend(headers);
    result.extend(bytes);
    result.extend(crc32fast::hash(&result).to_be_bytes());
    result
}

fn reply(api: ModelApi, call: bool) -> Vec<u8> {
    let name = "oppi__echo";
    let args = json!({"text":"example"});
    let text = if call { "Working" } else { "Finished" };
    let usage = json!({"input_tokens":10,"output_tokens":5,"total_tokens":15});
    let mut events = vec![];
    match api {
        ModelApi::Chat => {
            events.push(json!({"choices":[{"delta":{"content":text}}]}));
            if call {
                events.push(json!({"choices":[{"delta":{"tool_calls":[{"id":"a","index":0,"type":"function","function":{"name":name,"arguments":args.to_string()}}]}}]}));
            }
            events.push(json!({"choices":[{"delta":{},"finish_reason":if call{"tool_calls"}else{"stop"}}],"usage":usage}));
        }
        ModelApi::Responses => {
            events.push(json!({"type":"response.output_text.delta","delta":text}));
            let mut output = vec![];
            if call {
                let first = json!({"type":"reasoning","id":"rs_a","encrypted_content":"opaque-fixture","content":"never-replay","summary":[{"text":"never-replay"}]});
                let action = json!({"type":"function_call","id":"fc_a","call_id":"a","name":name,"arguments":args.to_string()});
                events.push(json!({"type":"response.output_item.done","item":action}));
                output.extend([first, action]);
            }
            events.push(json!({"type":"response.completed","response":{"status":"completed","usage":usage,"output":output}}));
        }
        ModelApi::Messages => {
            events.push(json!({"type":"message_start","message":{"content":[],"usage":{"input_tokens":10}}}));
            events.push(json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}));
            events.push(json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}));
            events.push(json!({"type":"content_block_stop","index":0}));
            if call {
                events.push(json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"a","name":name,"input":{}}}));
                events.push(json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":args.to_string()}}));
                events.push(json!({"type":"content_block_stop","index":1}));
            }
            events.push(json!({"type":"message_delta","delta":{"stop_reason":if call{"tool_use"}else{"end_turn"}},"usage":{"output_tokens":5}}));
            events.push(json!({"type":"message_stop"}));
        }
        ModelApi::Radius => {
            events.push(json!({"type":"start"}));
            events.push(json!({"type":"text_start","contentIndex":0}));
            events.push(json!({"type":"text_delta","contentIndex":0,"delta":text}));
            events.push(json!({"type":"text_end","contentIndex":0,"content":text}));
            if call {
                events.push(
                    json!({"type":"toolcall_start","contentIndex":1,"id":"a","toolName":name}),
                );
                events.push(json!({"type":"toolcall_end","contentIndex":1,"toolCall":{"type":"toolCall","id":"a","name":name,"arguments":args}}));
            }
            events.push(json!({"type":"done","reason":if call{"toolUse"}else{"stop"},"usage":{"input":9,"cacheRead":1,"output":5,"totalTokens":15}}));
        }
        ModelApi::Vertex => {
            events.push(json!({"candidates":[{"content":{"role":"model","parts":[{"text":"private","thought":true},{"text":text}]}}]}));
            if call {
                events.push(json!({"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"name":name,"args":args},"thoughtSignature":"opaque"}]}}]}));
            }
            events.push(json!({"candidates":[{"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":3,"thoughtsTokenCount":2,"totalTokenCount":15}}));
        }
        ModelApi::Bedrock => {
            let mut out = frame("messageStart", json!({"role":"assistant"}));
            out.extend(frame(
                "contentBlockDelta",
                json!({"contentBlockIndex":0,"delta":{"text":text}}),
            ));
            out.extend(frame("contentBlockStop", json!({"contentBlockIndex":0})));
            if call {
                out.extend(frame("contentBlockStart",json!({"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"a","name":name}}})));
                for piece in ["{\"text\":", "\"example\"}"] {
                    out.extend(frame(
                        "contentBlockDelta",
                        json!({"contentBlockIndex":1,"delta":{"toolUse":{"input":piece}}}),
                    ));
                }
                out.extend(frame("contentBlockStop", json!({"contentBlockIndex":1})));
            }
            out.extend(frame(
                "messageStop",
                json!({"stopReason":if call{"tool_use"}else{"end_turn"}}),
            ));
            out.extend(frame(
                "metadata",
                json!({"usage":{"inputTokens":10,"outputTokens":5,"totalTokens":15}}),
            ));
            return out;
        }
    }
    let mut out = events
        .iter()
        .map(|e| format!("data: {e}\n\n"))
        .collect::<String>();
    if api == ModelApi::Chat {
        out.push_str("data: [DONE]\n\n");
    }
    out.into_bytes()
}

#[test]
fn legacy_copilot_renews_a_rejected_token_once_and_keeps_the_same_account() {
    let local = Local::new();
    let path = local.root.join("auth.json");
    let id = "github-copilot";
    let access = "old;proxy-ep=proxy.individual.githubcopilot.com";
    let mut store = json!({"github-copilot":{"type":"oauth","access":access,"expires":4102444800000_i64,"refresh":"mock-gh-refresh","metadata":"keep"},"other":{"keep":true}});
    fs::write(&path, store.to_string()).unwrap();
    let token = "updated;proxy-ep=proxy.business.githubcopilot.com";
    let peer = local.serve(vec![
        (401, json!({"error":"secret"})),
        (200, json!({"token":token,"expires_at":4102444800_i64})),
        (
            200,
            json!({"data":[{"id":"gpt-5.3-codex","model_picker_enabled":true}]}),
        ),
    ]);
    let list = || github_copilot_models(None, &AuthSource::Environment, Duration::from_secs(3));
    assert_eq!(list().unwrap().len(), 1);
    let reqs = peer.join().unwrap();
    assert!(reqs[0].starts_with("GET /api.individual.githubcopilot.com/models "));
    assert!(reqs[1].starts_with("GET /api.github.com/copilot_internal/v2/token "));
    assert!(reqs[1].contains("Bearer mock-gh-refresh"));
    assert!(reqs[2].starts_with("GET /api.business.githubcopilot.com/models "));
    assert!(reqs[2].contains(token));
    let agent = ureq::Agent::new();
    let mut prior = parse_github_copilot_auth(&store).unwrap();
    let fresh = read_or_refresh_github_copilot_auth(&agent, Some(&prior)).unwrap();
    assert_eq!(fresh.access_token, token);
    prior.refresh_token = "changed-account".into();
    assert!(read_or_refresh_github_copilot_auth(&agent, Some(&prior)).is_err());

    store = read_github_copilot_auth_json(&path).unwrap();
    assert_eq!(store["other"]["keep"], true);
    assert_eq!(store[id]["metadata"], "keep");
    store[id]["expires"] = json!(1);
    fs::write(&path, store.to_string()).unwrap();
    let peer = local.serve(vec![
        (200, json!({"token":token,"expires_at":4102444800_i64})),
        (401, json!({})),
        (200, json!({"token":token,"expires_at":4102444800_i64})),
        (401, json!({"private":"never-echo"})),
    ]);
    assert_eq!(list().unwrap_err(), "HTTP 401");
    assert_eq!(peer.join().unwrap().len(), 4);
    let peer = local.serve(vec![(403, json!({"private":"never-echo"}))]);
    assert_eq!(list().unwrap_err(), "HTTP 403");
    assert_eq!(peer.join().unwrap().len(), 1);
    assert_eq!(
        github_copilot_host_at(&path).unwrap().as_deref(),
        Some("github.com")
    );
    store[id]["enterpriseUrl"] = json!("Studio.GHE.COM");
    store[id]["enterpriseDomain"] = json!("studio.ghe.com");
    fs::write(&path, store.to_string()).unwrap();
    assert_eq!(
        github_copilot_host_at(&path).unwrap().as_deref(),
        Some("studio.ghe.com")
    );
    assert_eq!(
        billing_target(id, &AuthSource::Environment).unwrap(),
        "Copilot Enterprise · studio.ghe.com"
    );
    let peer = local.serve(vec![
        (200, json!({"token":token,"expires_at":4102444800_i64})),
        (
            200,
            json!({"data":[{"id":"gpt-5.3-codex","model_picker_enabled":true}]}),
        ),
    ]);
    assert_eq!(list().unwrap().len(), 1);
    let reqs = peer.join().unwrap();
    assert!(reqs[0].starts_with("GET /api.studio.ghe.com/copilot_internal/v2/token "));
    assert!(reqs[1].starts_with("GET /copilot-api.studio.ghe.com/models "));
    store[id]["enterpriseUrl"] = Value::Null;
    assert_eq!(
        parse_github_copilot_auth(&store)
            .unwrap()
            .enterprise_domain
            .as_deref(),
        Some("studio.ghe.com")
    );
    for wrong in [
        json!("another.ghe.com"),
        json!(42),
        json!("team.ghe.com/path"),
    ] {
        store[id]["enterpriseUrl"] = wrong;
        fs::write(&path, store.to_string()).unwrap();
        assert!(github_copilot_host_at(&path).is_err());
        assert!(!github_copilot_auth_present_at(&path));
        assert!(list().is_err());
    }
}

#[test]
fn legacy_codex_renews_the_original_client_and_does_not_replace_another_account() {
    let local = Local::new();
    let path = local.root.join("auth.json");
    let access = |account: &str, seq: u32| {
        format!(
            "e30.{}.test",
            URL_SAFE_NO_PAD.encode(
                json!({
                    "client_id":"test-app", "nonce":seq,
                    "https://api.openai.com/auth":{"chatgpt_account_id":account}
                })
                .to_string()
            )
        )
    };
    let response = |account: &str, seq: u32| json!({"access_token":access(account,seq),"expires_in":3600,"refresh_token":format!("rotate-{seq}")});
    fs::write(&path,json!({"openai-codex":{
        "type":"oauth","accountId":"first","access":access("first",0),"refresh":"rotate-0","expires":1,
        "metadata":"keep"},"other":{"keep":true}}).to_string()).unwrap();
    let agent = ureq::Agent::new();
    let peer = local.serve(vec![
        (200, response("first", 1)),
        (200, response("first", 2)),
        (200, response("second", 3)),
        (401, json!({"error":"never-echo"})),
    ]);
    let old = codex_request_auth(&agent, None).unwrap();
    assert_eq!(old.access_token, access("first", 1));
    let new = codex_request_auth(&agent, Some(&old)).unwrap();
    assert_eq!(new.access_token, access("first", 2));
    assert_eq!(
        codex_request_auth(&agent, Some(&old)).unwrap().access_token,
        new.access_token
    );
    let before = fs::read(&path).unwrap();
    assert!(codex_request_auth(&agent, Some(&new)).is_err());
    let error = codex_request_auth(&agent, Some(&new))
        .err()
        .unwrap()
        .message;
    assert!(error.contains("401") && !error.contains("never-echo"));
    assert_eq!(fs::read(&path).unwrap(), before);
    let saved = read_codex_auth_json(&path).unwrap();
    assert_eq!(saved["openai-codex"]["metadata"], "keep");
    assert_eq!(saved["other"]["keep"], true);
    let requests = peer.join().unwrap();
    for (r, seq) in requests.iter().zip([0, 1, 2, 2]) {
        assert!(r.contains("client_id=test-app"));
        assert!(r.contains(&format!("refresh_token=rotate-{seq}")));
    }
}

#[test]
fn copilot_devices_refresh_only_the_chosen_profile_and_use_the_correct_catalog() {
    let local = Local::new();
    let id = "github-copilot";
    let server=local.serve(vec![
        (200,json!({"user_code":"ABC-123","device_code":"opaque","interval":1,"expires_in":600,"verification_uri":"https://github.com/login/device"})),
        (200,json!({"error":"authorization_pending"})),
        (200,json!({"access_token":"ghu_access","refresh_token":"ghr_refresh","expires_in":3600})),
        (401,json!({"message":"SECRET"})),
        (200,json!({"access_token":"ghu_renewed","refresh_token":"ghr_rotated","expires_in":3600})),
        (200,json!({"data":[
            {"id":"enabled","model_picker_enabled":false,"policy":{"state":"enabled"}},
            {"id":"blocked","model_picker_enabled":false,"policy":{"state":"disabled"}},
            {"id":"decision","capabilities":{"type":"decisions"},"policy":{"state":"enabled"}}
        ]})),
        (200,json!({"data":[{"id":"pat-model","model_picker_enabled":true}]})),
        (200,json!({"data":[{"id":"org-model","model_picker_enabled":true}]}))
    ]);
    let mut device =
        DeviceLogin::with_client(id, "work", "oppi-fixture".into(), false, None).unwrap();
    assert!(device.poll().unwrap().is_none());
    let (_, source) = device.poll().unwrap().unwrap().save().unwrap();
    assert!(save_key(id, "ghp_classic").is_err());
    save_key(id, "github_pat_unrelated").unwrap();
    cloud::ENV.with(|e| {
        e.borrow_mut()
            .insert("COPILOT_GITHUB_TOKEN".into(), "github_pat_terminal".into())
    });
    let models = github_copilot_models(None, &source, Duration::from_secs(3)).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "enabled");
    assert_eq!(
        github_copilot_models(None, &AuthSource::Token, Duration::from_secs(3)).unwrap()[0].id,
        "pat-model"
    );
    cloud::ENV.with(|e| {
        e.borrow_mut()
            .insert("COPILOT_GITHUB_TOKEN".into(), "ghs_org_installation".into())
    });
    assert_eq!(
        github_copilot_models(None, &AuthSource::Token, Duration::from_secs(3)).unwrap()[0].id,
        "org-model"
    );
    assert!(
        billing_target(id, &AuthSource::Token)
            .unwrap()
            .contains("organization billing")
    );
    assert!(save_key(id, "ghs_org_installation").is_err());
    let requests = server.join().unwrap();
    assert!(
        requests[0].contains("github.com/login/device/code")
            && requests[0].contains("client_id=oppi-fixture")
    );
    assert!(
        requests[3].contains("Bearer ghu_access")
            && requests[4].contains("refresh_token=ghr_refresh")
    );
    assert!(
        requests[5].contains("/api.githubcopilot.com/models")
            && requests[5].contains("Bearer ghu_renewed")
    );
    assert!(requests[6].contains("Bearer github_pat_terminal"));
    assert!(requests[7].contains("Bearer ghs_org_installation"));
    assert!(
        requests
            .iter()
            .all(|r| !r.contains("unrelated") && !r.contains("vscode"))
    );
    remove(id, &source).unwrap();
    assert!(present(id, &AuthSource::SavedKey));
    assert!(github_copilot_models(None, &source, Duration::from_secs(2)).is_err());
    let issued = token(
        id,
        &json!({"access_token":"gho_static"}),
        "oppi-fixture",
        &Value::Null,
        None,
        false,
    )
    .unwrap();
    assert_eq!(issued["expires"], i64::MAX);
    assert!(refresh(id, &issued).is_err());
    for (response, prior) in [
        (
            json!({"access_token":"github_pat_not_a_grant"}),
            Value::Null,
        ),
        (
            json!({"access_token":"ghu_new","refresh_token":"ghr_new"}),
            Value::Null,
        ),
        (
            json!({"access_token":"ghu_new","expires_in":300,"refresh_token":"ghu_not_refresh"}),
            Value::Null,
        ),
        (
            json!({"access_token":"ghu_new"}),
            json!({"refresh":"ghr_previous"}),
        ),
    ] {
        assert!(token(id, &response, "oppi-fixture", &prior, None, false).is_err());
    }
}

#[test]
fn copilot_enterprise_keeps_the_tenant_when_rotating_and_preserves_personal_credentials() {
    let local = Local::new();
    let id = GITHUB_COPILOT_PROVIDER_ID;
    let host = "team.ghe.com";
    let legacy = local.root.join("auth.json");
    let original =
        json!({id:{"type":"oauth","refresh":"gho_legacy","access":"legacy","expires":i64::MAX}})
            .to_string();
    fs::write(&legacy, &original).unwrap();
    let personal = Grant {
        id: id.into(),
        profile: "main".into(),
        previous: Value::Null,
        credentials: json!({"access":"gho_personal","clientId":"app","expires":i64::MAX}),
    }
    .save()
    .unwrap()
    .1;
    cloud::ENV.with(|e| {
        e.borrow_mut()
            .insert("OPPI_GITHUB_CLIENT_ID".into(), "enterprise-app".into())
    });
    let device = |url: &str| json!({"device_code":"opaque","user_code":"ABC-123","interval":1,"expires_in":600,"verification_uri":url});
    let gateway = |name: &str| json!({"token":format!("{name};proxy-ep=proxy.individual.githubcopilot.com;"),"expires_at":4102444800_i64});
    let models = json!({"data":[{"id":"tenant-model","model_picker_enabled":true}]});
    let server = local.serve(vec![
        (200, device("https://team.ghe.com/login/device")),
        (200, json!({"error":"slow_down","interval":7})),
        (
            200,
            json!({"access_token":"ghu_work","refresh_token":"ghr_work","expires_in":3600}),
        ),
        (200, gateway("tenant-one")),
        (401, json!({"error":"secret"})),
        (401, json!({"message":"secret"})),
        (
            200,
            json!({"access_token":"ghu_new","refresh_token":"ghr_new","expires_in":3600}),
        ),
        (200, gateway("tenant-two")),
        (200, models.clone()),
        (200, models),
        (200, device("https://github.com/login/device")),
        (200, device("https://team.ghe.com/login/device")),
        (200, json!({"error":"expired_token"})),
    ]);
    assert!(DeviceLogin::github("main", Some(host)).is_err());
    let mut device = DeviceLogin::github("work", Some("https://TEAM.ghe.com/")).unwrap();
    assert_eq!(device.url, "https://team.ghe.com/login/device");
    assert!(device.poll().unwrap().is_none());
    assert_eq!(device.interval, Duration::from_secs(7));
    let source = device.poll().unwrap().unwrap().save().unwrap().1;
    assert!(billing_target(id, &source).unwrap().contains(host));
    assert!(allowance::copilot(&source).is_err_and(|e| e.contains("enterprise")));
    assert!(
        github_copilot_models(
            Some("https://api.githubcopilot.com"),
            &source,
            Duration::from_secs(1)
        )
        .is_err()
    );
    for _ in 0..2 {
        assert_eq!(
            github_copilot_models(None, &source, Duration::from_secs(2)).unwrap()[0].id,
            "tenant-model"
        );
    }
    assert!(DeviceLogin::github("work", Some("other.ghe.com")).is_err());
    assert!(DeviceLogin::github("work", None).is_err());
    let mut expired = DeviceLogin::github("work", None).unwrap();
    assert!(expired.poll().is_err_and(|e| e.contains("expired")));
    let reqs = server.join().unwrap();
    assert!(
        reqs.iter()
            .all(|r| r.lines().next().unwrap().contains("team.ghe.com/")
                && !r.contains("gho_personal")
                && !r.contains("gho_legacy"))
    );
    assert!(
        reqs[0].starts_with("POST /team.ghe.com/login/device/code ")
            && reqs[0].contains("client_id=enterprise-app")
    );
    assert!(reqs[3].contains("Bearer ghu_work"));
    assert!(
        reqs[4].contains("Bearer tenant-one;")
            && reqs[4].starts_with("GET /copilot-api.team.ghe.com/models ")
    );
    assert!(
        reqs[6].contains("refresh_token=ghr_work") && reqs[6].contains("client_id=enterprise-app")
    );
    assert!(reqs[7].contains("Bearer ghu_new"));
    assert!(
        reqs[8..=9]
            .iter()
            .all(|r| r.contains("Bearer tenant-two;") && !r.contains("ghu_new"))
    );
    let entry = read_store(&storage_path()).unwrap();
    assert_eq!(entry["accounts"][id]["work"]["refresh"], "ghr_new");
    remove(id, &source).unwrap();
    assert!(!present(id, &source));
    assert_eq!(
        resolve(
            DirectModelProviderKind::GitHubCopilot,
            &personal,
            None,
            &LoginPin::default()
        )
        .unwrap(),
        "gho_personal"
    );
    assert_eq!(fs::read_to_string(&legacy).unwrap(), original);
}

#[test]
fn copilot_rejects_bad_hosts_and_recovers_expired_grants_without_changing_tenant() {
    let local = Local::new();
    for host in [
        "github.com",
        "ghe.com",
        "https://acme.ghe.com/login",
        "http://team.ghe.com",
        "a.b.ghe.com",
        "-a.ghe.com",
        "a_.ghe.com",
        "team.ghe.com.evil.example",
        "evil@team.ghe.com",
        "team.ghe.com:443",
        "127.0.0.1",
        "team.ghe.com?test",
        "/team.ghe.com",
    ] {
        assert!(enterprise_domain(host).is_err(), "{host}");
    }
    let id = GITHUB_COPILOT_PROVIDER_ID;
    let profile = "studio";
    let source = Grant { id:id.into(),profile:profile.into(),previous:Value::Null,
        credentials:json!({"access":"ghu_expired","refresh":"ghr_old","expires":0,"clientId":"oppi","enterpriseUrl":"studio.ghe.com"}) }.save().unwrap().1;
    let server = local.serve(vec![(
        200,
        json!({"error":"bad_refresh_token","error_description":"SECRET"}),
    )]);
    assert!(
        github_copilot_models(None, &source, Duration::from_secs(2))
            .is_err_and(|e| e.contains("Reconnect") && !e.contains("SECRET"))
    );
    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("POST /studio.ghe.com/login/oauth/access_token "));
    assert_eq!(
        copilot_enterprise(profile, None).unwrap().as_deref(),
        Some("studio.ghe.com")
    );
    assert!(!present(id, &source));
    assert!(
        saved_sources()
            .unwrap()
            .contains(&(id.into(), source.clone(), true))
    );
    assert!(copilot_enterprise(profile, Some("other.ghe.com")).is_err());
    remove(id, &source).unwrap();
}

#[test]
fn muse_code_does_not_substitute_a_saved_meta_api_key() {
    let _local = Local::new();
    let src = AuthSource::Account("main".into());
    save_key("meta", "LLM_123_fixture_model_key").unwrap();
    assert!(!supports_account("meta"));
    assert!(
        resolve(
            DirectModelProviderKind::Catalog(PiProvider::find("meta").unwrap()),
            &src,
            None,
            &LoginPin::default()
        )
        .unwrap_err()
        .contains("Muse Code")
    );
}

#[test]
fn incomplete_responses_and_errors_do_not_leak_or_commit_partial_calls() {
    let mut bytes = reply(ModelApi::Responses, true);
    let terminal = String::from_utf8_lossy(&bytes)
        .find("response.completed")
        .unwrap();
    bytes.truncate(terminal);
    for marker in ["response.failed", "response.completed", "error"] {
        let wire = format!(
            "data: {}\n\n",
            json!({"type":marker,"message":"SECRET","response":{"status":"failed","error":{"message":"SECRET"}}})
        );
        let error = parse_openai_codex_stream(wire.as_bytes(), &BTreeMap::new(), None).unwrap_err();
        assert!(!error.message.contains("SECRET"));
    }
    assert!(
        parse_openai_codex_stream(b"data: [DONE]\n\n".as_slice(), &BTreeMap::new(), None).is_err()
    );
    assert!(parse_openai_codex_stream(bytes.as_slice(), &BTreeMap::new(), None).is_err());
}

#[test]
fn damaged_or_unfinished_blocks_do_not_dispatch_calls() {
    for api in [ModelApi::Bedrock, ModelApi::Vertex, ModelApi::Radius] {
        let bytes = reply(api, true);
        let tools = BTreeMap::from([(
            "oppi__echo".to_string(),
            ToolDefinition {
                name: "echo".into(),
                namespace: Some("oppi".into()),
                ..Default::default()
            },
        )]);
        for i in [0, 5, bytes.len() / 2, bytes.len() - 6] {
            assert!(
                structured::read(&bytes[..i], api, &tools, None).is_err(),
                "{api:?} at {i}"
            );
        }
        if api == ModelApi::Bedrock {
            for i in [0, 8, 12, bytes.len() - 1] {
                let mut damaged = bytes.clone();
                damaged[i] ^= 1;
                assert!(structured::read(damaged.as_slice(), api, &tools, None).is_err());
            }
        }
    }
}

#[test]
fn copilot_billing_uses_only_the_chosen_github_user_and_never_organization_tokens() {
    let local = Local::new();
    let source = AuthSource::SavedKey;
    let id = "github-copilot";
    save_key(id, "github_pat_onlymine").unwrap();
    let user = json!({"login":"person-1","email":"unused@example.invalid"});
    let report = json!({"user":"person-1","timePeriod":{"year":2026},"usageItems":[
        {"product":"Copilot AI Credits","unitType":"ai-credits","grossQuantity":28.5,"netQuantity":0},
        {"product":"Copilot","unitType":"credits","grossQuantity":20,"netQuantity":5.5}]});
    let mut wrong = report.clone();
    wrong["user"] = json!("other");
    let server = local.serve(vec![
        (200, user.clone()),
        (200, report.clone()),
        (200, user.clone()),
        (200, wrong),
        (200, user),
        (403, json!({"message":"github_pat_onlymine"})),
        (200, json!({"login":"../other"})),
    ]);
    let fetch = || allowance::copilot(&source);
    let status = fetch().unwrap();
    assert_eq!(status.details[0].1, "48.50 AI credits");
    assert_eq!(status.details[1].1, "5.50 AI credits");
    assert!(fetch().is_err());
    assert!(fetch().is_err_and(|e| e.contains("Plan read") && !e.contains("onlymine")));
    assert!(fetch().is_err());
    for (i, req) in server.join().unwrap().iter().enumerate() {
        let path = if i % 2 == 0 {
            "user"
        } else {
            "users/person-1/settings/billing/ai_credit/usage"
        };
        assert!(req.starts_with(&format!("GET /api.github.com/{path} ")));
        assert!(req.contains("Bearer github_pat_onlymine") && req.contains("2026-03-10"));
    }
    cloud::ENV.with(|e| {
        e.borrow_mut()
            .insert("COPILOT_GITHUB_TOKEN".into(), "ghs_installation".into())
    });
    assert!(allowance::copilot(&AuthSource::Token).is_err());
    assert!(!allowance::supported(id, &AuthSource::Environment));
    let (_,account)=Grant{id:id.into(),profile:"work".into(), previous:Value::Null,
        credentials:json!({"access":"ghu_old","refresh":"ghr_first","clientId":"oppi","expires":now_millis_i64()+3_600_000})}.save().unwrap();
    let server = local.serve(vec![
        (401, json!({})),
        (
            200,
            json!({"access_token":"ghu_new","refresh_token":"ghr_second","expires_in":900}),
        ),
        (200, json!({"login":"person-1"})),
        (200, report),
    ]);
    assert_eq!(
        allowance::copilot(&account).unwrap().details,
        status.details
    );
    let rows = server.join().unwrap();
    assert!(rows[0].contains("Bearer ghu_old") && rows[1].contains("ghr_first"));
    assert!(rows[2..].iter().all(|r| r.contains("Bearer ghu_new")));
}

#[test]
fn command_code_keeps_credits_scoped_to_the_selected_organization() {
    let local = Local::new();
    let p = PiProvider::find("commandcode").unwrap();
    save_key(p.id(), "org-fixture").unwrap();
    let server=local.serve(vec![
        (200,json!({"data":{"user":{"id":"fixture"},"org":{"id":"org/sandbox&more"}}})),
        (200,json!({"data":{"windowLimits":{"fiveHour":{"cap":10,"used":2},"weekly":{"exceeded":true}},
        "credits":{"monthlyCredits":20,"freeCredits":5,"purchasedCredits":15}}})),
        (200,json!({"user":{"id":"fixture"},"org":{"login":"redacted"}})),
        (403,json!({"message":"never-echo org-fixture"})),
        (200,json!({"email":"no-user-id"}))
    ]);
    let fetch = || allowance::fetch(p, &AuthSource::SavedKey, None);
    let result = fetch().unwrap();
    assert_eq!(result.details[0].1, "40 credits");
    assert_eq!(result.five_hour_left, Some(80.));
    assert_eq!(result.week_left, Some(0.));
    assert!(fetch().is_err());
    assert!(fetch().is_err_and(|e| e.contains("403") && !e.contains("org-fixture")));
    assert!(fetch().is_err());
    for (i, r) in server.join().unwrap().iter().enumerate() {
        let path = if i == 1 {
            "billing/credits?orgId=org%2Fsandbox%26more"
        } else {
            "whoami"
        };
        assert!(r.starts_with(&format!("GET /api.commandcode.ai/alpha/{path} ")));
        assert!(r.contains("Bearer org-fixture"));
    }
}

#[test]
fn nexus_reports_only_the_callers_list_price_estimate() {
    let local = Local::new();
    let id = "fireworks-nexus";
    let p = PiProvider::find(id).unwrap();
    save_key(id, "fw_fixture_estimate").unwrap();
    let server = local.serve(vec![
        (200,json!({})),
        (200,json!({"total":{"actualTotalCost":{"currencyCode":"USD","units":"2","nanos":450000000},"baselineCost":{"units":"9"}},"email":"private"})),
        (200,json!({})),
        (200,json!({"total":{"actualTotalCost":{"currencyCode":"USD","units":"1","nanos":1000000000}}})),
        (403,json!({"error":"fw_fixture_estimate"})),
    ]);
    let fetch = || allowance::fetch(p, &AuthSource::SavedKey, None);
    assert_eq!(
        fetch().unwrap().details,
        [("Personal · month est.".into(), "$2.4500".into())]
    );
    assert!(fetch().is_err());
    assert!(!fetch().err().unwrap().contains("fw_fixture_estimate"));
    let sent = server.join().unwrap();
    for req in &sent {
        assert!(req.contains("Bearer fw_fixture_estimate"));
        if req.starts_with("POST ") {
            assert!(
                req.starts_with("POST /api.fireworks.ai/v1/accounts/test-org/usageSavings:query ")
            );
            let body: Value = serde_json::from_str(req.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(body["scope"], "SELF");
            assert_eq!(body["startDate"]["day"], 1);
            assert!(body["endDate"]["day"].as_u64().is_some());
        }
    }
}

#[test]
fn usage_probes_only_send_the_selected_key_and_return_numeric_data() {
    let local = Local::new();
    let mut ids = BTreeSet::from(["commandcode", "fireworks-nexus"]); // Multi-step lookups tested above.
    assert!(!allowance::supported("litellm", &AuthSource::Local));
    for (id, mut body, five, week, field) in [
        (
            "stencil",
            json!({"windows":{"rolling5h":{"usedFraction":0.2},"weekly7d":{"state":"exhausted","usedFraction":1.1}}}),
            Some(80.),
            Some(0.),
            "",
        ),
        (
            "charm-hyper",
            json!({"balance":34.25}),
            None,
            None,
            "34.25 Hypercredits",
        ),
        (
            "litellm",
            json!({"info":{"spend":4,"max_budget":24,"key":"private"}}),
            None,
            None,
            "$24.0000",
        ),
        (
            "neuralwatt",
            json!({"balance":{"credits_remaining_usd":2},"daily_free_energy":{"kwh_remaining":1.75},"subscription":{"in_overage":true}}),
            None,
            None,
            "1.75 kWh left",
        ),
        (
            "cline-pass",
            json!({"data":{"limits":[{"type":"monthly","percentUsed":4},{"type":"weekly","percentUsed":11},{"type":"five_hour","percentUsed":75}]}}),
            Some(25.),
            Some(89.),
            "96% left",
        ),
        (
            "opencode-go",
            json!({"usage":{"rolling":{"percent":30},"weekly":{"percent":97,"status":"rate-limited"},"monthly":{"percent":50}}}),
            Some(70.),
            Some(0.),
            "50% left",
        ),
        (
            "openrouter",
            json!({"data":{"usage":1.2,"limit_remaining":0,"limit":1000}}),
            None,
            None,
            "$0.0000",
        ),
        (
            "minimax-code",
            json!({"model_remains":[{"model_name":"general","current_interval_status":1,"current_interval_used_percent":"8%","current_weekly_status":2}]}),
            Some(92.),
            Some(0.),
            "",
        ),
        (
            "kimi-coding",
            json!({"limits":[{"window":{"duration":300,"timeUnit":"TIME_UNIT_MINUTE"},"detail":{"limit":"20","used":4}}],"usages":{"limit_month_total":{"used_ratio":0.1}}}),
            Some(80.),
            None,
            "90% left",
        ),
        (
            "kimi-code-global",
            json!({"usages":{"limit_5h":{"used_ratio":0.6}},"totalQuota":{"limit":5,"remaining":4}}),
            Some(40.),
            None,
            "80% left",
        ),
        (
            "zai",
            json!({"success":true,"data":{"limits":[{"type":"TOKENS_LIMIT","unit":3,"number":5,"percentage":99},{"type":"CREDIT_LIMIT","unit":6,"percentage":15}]}}),
            Some(1.),
            Some(85.),
            "",
        ),
        (
            "synthetic",
            json!({"subscription":{"limit":30,"requests":21},"planWeeklyLimit":{"percentRemaining":71}}),
            None,
            Some(71.),
            "9 requests",
        ),
        (
            "venice",
            json!({"data":{"balances":{"USD":4.05,"DIEM":3}}}),
            None,
            None,
            "$4.0500",
        ),
        (
            "umans",
            json!({"usage":{"weighted_remaining_requests":48,"remaining_requests":80}}),
            None,
            None,
            "48 requests",
        ),
        (
            "coralbricks",
            json!({"currency":"USD","balance":4.2}),
            None,
            None,
            "$4.2000",
        ),
    ] {
        ids.insert(id);
        let p = PiProvider::find(id).unwrap();
        let quota = allowance::endpoint(id).unwrap();
        let origin = |url: &str| url::Url::parse(url).unwrap().origin();
        assert_eq!(
            origin(&quota),
            origin(&p.spec().models[&p.spec().initial].base),
            "{id}"
        );
        save_key(id, "only-this-key").unwrap();
        cloud::ENV.with(|e| {
            e.borrow_mut()
                .insert(p.spec().env.clone(), "wrong-secret".into())
        });
        body["label"] = json!("private upstream data");
        let server = local.serve(vec![
            (200, body),
            (403, json!({"message":"only-this-key"})),
            (200, json!({"usage":{"rolling":{"percent":"NaN"}}})),
        ]);
        let fetch = || allowance::fetch(p, &AuthSource::SavedKey, None);
        let usage = fetch().unwrap();
        assert_eq!(usage.five_hour_left, five, "{id}");
        assert_eq!(usage.week_left, week, "{id}");
        let display = format!("{:?}", usage.details);
        assert!(
            display.contains(field) && !display.contains("private"),
            "{id}: {display}"
        );
        assert!(fetch().is_err_and(|e| e.contains("403") && !e.contains("only-this-key")));
        assert!(fetch().is_err());
        for request in server.join().unwrap() {
            if id == "litellm" {
                assert!(!request.lines().next().unwrap().contains('?'));
            }
            if id == "stencil" {
                assert!(request.to_lowercase().contains("x-stencil-client: oppi/"));
            }
            assert!(
                request.starts_with("GET ")
                    && request.contains("only-this-key")
                    && !request.contains("wrong-secret")
            );
            assert!(request.contains(url::Url::parse(&quota).unwrap().path()));
        }
    }
    assert!(
        PiProvider::all()
            .filter(|p| allowance::endpoint(p.id()).is_some())
            .all(|p| ids.contains(p.id()))
    );
    let (id,source)=Grant{id:"kimi-coding".into(), profile:"work".into(), previous:Value::Null,
       credentials:json!({"access":"old","refresh":"first","clientId":"oppi","expires":now_millis_i64()+3_600_000})}.save().unwrap();
    let server = local.serve(vec![
        (401, json!({})),
        (
            200,
            json!({"access_token":"new","refresh_token":"second","expires_in":900}),
        ),
        (200, json!({"usages":{"limit_5h":{"used_ratio":0.1}}})),
    ]);
    assert_eq!(
        allowance::fetch(PiProvider::find(&id).unwrap(), &source, None)
            .unwrap()
            .five_hour_left,
        Some(90.)
    );
    let requests = server.join().unwrap();
    assert!(
        requests[0].contains("Bearer old")
            && requests[1].contains("first")
            && requests[2].contains("Bearer new")
    );
}

#[test]
fn glab_uses_the_os_login_and_only_short_lived_grants_reach_duo() {
    let local = Local::new();
    let bin = local
        .root
        .join(format!("glab{}", std::env::consts::EXE_SUFFIX));
    assert!(
        Command::new("rustc")
            .arg("--edition=2024")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/glab.rs"))
            .arg("-o")
            .arg(bin)
            .status()
            .unwrap()
            .success()
    );
    cloud::ENV.with(|e| {
        e.borrow_mut().extend([
            ("PATH".into(), local.root.to_string_lossy().to_string()),
            ("GITLAB_TOKEN".into(), "not-this-account".into()),
        ]);
    });
    let mode = local.root.join("glab-mode");
    let client = bridge::Client::GitLab;
    fs::write(&mode, "oppi-fixture-plaintext").unwrap();
    assert!(
        client
            .status(&AuthSource::Bridge)
            .unwrap_err()
            .contains("keyring")
    );
    fs::write(&mode, "oppi-fixture-signed-out").unwrap();
    assert_eq!(client.status(&AuthSource::Bridge).unwrap(), None);
    client.login(&AuthSource::Bridge).unwrap();
    assert!(
        !client
            .status(&AuthSource::Bridge)
            .unwrap()
            .unwrap()
            .contains("secret-identity")
    );
    assert_eq!(
        client.models(&AuthSource::Bridge).unwrap().len(),
        PiProvider::find("gitlab-duo").unwrap().models().count()
    );

    let request = ModelRequest {
        images: Default::default(),
        thread_id: "thread-a".into(),
        turn_id: "turn".into(),
        input: "Try a tool".into(),
        history: vec![],
        continuation: 0,
    };
    for (model, api) in [
        ("duo-chat-gpt-5-2", ModelApi::Chat),
        ("duo-chat-gpt-5-2-codex", ModelApi::Responses),
        ("duo-chat-sonnet-4-6", ModelApi::Messages),
    ] {
        let mut cfg = config("gitlab-duo", AuthSource::Bridge);
        cfg.model = model.into();
        cfg.stream = true;
        let tools = vec![ToolDefinition {
            name: "echo".into(),
            namespace: Some("oppi".into()),
            ..Default::default()
        }];
        let mut provider = model_provider(Some(cfg), vec![], tools.clone(), None).unwrap();
        let server = local.serve_bytes(vec![
            (401, b"{}".to_vec()),
            (200, reply(api, true)),
            (200, reply(api, false)),
        ]);
        let (tx, rx) = mpsc::sync_channel(10);
        let first = provider.next_step(&request, Some(&tx)).unwrap();
        assert_eq!(first.known_token_delta, 15);
        assert_eq!(rx.try_iter().collect::<String>(), "Working");
        assert_eq!(first.diagnostics[0].metadata["authSource"], "bridge");
        let call = &first.step.tool_calls[0];
        let state = provider.snapshot().unwrap();
        assert!(
            !json!({"config":state.config,"messages":state.messages})
                .to_string()
                .contains("glab-grant")
        );
        let mut resumed = model_provider(None, vec![], tools, Some(state)).unwrap();
        resumed
            .observe_tool_result(
                call,
                &ToolResult {
                    call_id: call.id.clone(),
                    status: ToolResultStatus::Ok,
                    output: Some("fixture-reply".into()),
                    error: None,
                },
            )
            .unwrap();
        assert!(
            resumed
                .next_step(&request, Some(&tx))
                .unwrap()
                .step
                .final_response
        );
        assert_eq!(rx.try_iter().collect::<String>(), "Finished");
        let sent = server.join().unwrap();
        let mut grants = std::collections::BTreeSet::new();
        for r in &sent {
            let (head, body) = r.split_once("\r\n\r\n").unwrap();
            assert!(head.starts_with("POST /cloud.gitlab.com/ai/v1/proxy/"));
            assert!(head.contains("x-gitlab-global-user-id: user") && !head.contains(": bad"));
            assert!(!r.contains("not-this-account") && !body.contains("glab-grant"));
            assert!(
                grants.insert(
                    head.lines()
                        .find(|line| line.contains("Bearer glab-grant-"))
                        .unwrap()
                )
            );
        }
        assert!(sent[2].contains("fixture-reply"));
    }
    for failure in ["rejected", "corrupt", "plaintext", "signed-out"] {
        fs::write(&mode, format!("oppi-fixture-{failure}")).unwrap();
        let err = first_step(config("gitlab-duo", AuthSource::Bridge)).unwrap_err();
        assert!(!err.message.contains("secret-") && !err.message.contains("never-forward"));
        assert!(
            err.message.contains("GitLab") || err.message.contains("glab"),
            "{}",
            err.message
        );
    }
}

#[test]
fn every_provider_and_api_streams_calls_resumes_and_counts_usage() {
    let local = Local::new();
    let mut routes = vec![
        ("google", "gemini-3-flash-preview", ModelApi::Vertex),
        ("github-copilot", "gpt-5.5", ModelApi::Responses),
        ("github-copilot", "claude-sonnet-4.6", ModelApi::Messages),
        ("github-copilot", "grok-4.7", ModelApi::Responses),
        ("github-copilot", "gemini-helium", ModelApi::Chat),
    ];
    for p in PiProvider::all() {
        let mut apis = vec![];
        for (model, spec) in p.models_for(&AuthSource::SavedKey) {
            if !apis.contains(&spec.api) {
                routes.push((p.id(), model, spec.api));
                apis.push(spec.api);
            }
        }
        assert_eq!(!apis.is_empty(), p.supports_api_key());
        if !p.supports_api_key() {
            assert!(p.models().all(|(_, m)| m.requires_account));
        }
        for (model, spec) in p.models().filter(|(_, m)| m.requires_account) {
            routes.push((p.id(), model, spec.api));
        }
    }
    let mut account_routes = std::collections::BTreeSet::new();
    let mut runs = 0;
    for (id, model, api, source) in routes.into_iter().flat_map(|(id, model, api)| {
        [
            AuthSource::SavedKey,
            AuthSource::KeyProfile("studio".into()),
            AuthSource::Account("test".into()),
        ]
        .into_iter()
        .chain((id == "github-copilot").then(|| AuthSource::Account("enterprise".into())))
        .map(move |src| (id, model, api, src))
    }) {
        let needs_account = PiProvider::find(id)
            .and_then(|p| p.model(model))
            .is_some_and(|m| m.requires_account);
        let account = matches!(&source, AuthSource::Account(_));
        if (account && !supports_account(id)) || (needs_account && !account) {
            continue;
        }
        let renew = account && !matches!(id, "anthropic" | "openrouter" | "otari");
        let enterprise = matches!(&source,AuthSource::Account(name) if name=="enterprise");
        let prefix = match id {
            "firepass" => "fpk_",
            "anthropic" if account => "sk-ant-oat01-",
            "github-copilot" if account => "ghu_",
            _ => "github_pat_",
        };
        let key = format!(
            "{prefix}fixture_{id}_{api:?}_{}",
            source.label().replace(':', "_")
        );
        if let AuthSource::Account(name) = &source {
            account_routes.insert(id);
            if id == "anthropic" {
                cloud::ENV.with(|e| {
                    e.borrow_mut().insert(
                        "ANTHROPIC_CONFIG_DIR".into(),
                        local.root.to_string_lossy().to_string(),
                    )
                });
                for folder in ["configs", "credentials"] {
                    fs::create_dir_all(local.root.join(folder)).unwrap();
                }
                fs::write(local.root.join("configs/test.json"),json!({"version":"1.0","authentication":{"type":"user_oauth"},"workspace_id":"wrkspc_test"}).to_string()).unwrap();
                fs::write(local.root.join("credentials/test.json"),json!({"access_token":key,"scope":"user:developer user:inference","expires_at":4102444800_i64}).to_string()).unwrap();
                assert_eq!(anthropic::link(name, false).unwrap(), source);
            } else {
                let mut credentials = json!({"access":key,"clientId":"oppi","expires":i64::MAX,"binding":cloud::binding(id).unwrap()});
                if renew {
                    credentials["access"] = json!("expired-secret");
                    credentials["expires"] = json!(0);
                    credentials["refresh"] = json!("renew-secret");
                }
                if enterprise {
                    credentials["enterpriseUrl"] = json!("team.ghe.com");
                }
                if id == "openai" {
                    credentials["sub"] = json!("account-test");
                    credentials["scope"] = json!(DIRECT);
                }
                Grant {
                    id: id.into(),
                    profile: name.clone(),
                    previous: Value::Null,
                    credentials,
                }
                .save()
                .unwrap();
            }
        } else {
            save_private_key(id, &source, &key, &[]).unwrap();
        }
        runs += 1;
        let mut replies = vec![(200, reply(api, true)), (200, reply(api, false))];
        if id == "gitlab-duo" {
            replies.insert(0,(200,json!({"token":"gateway-access","headers":{"X-Gitlab-Global-User-Id":"user","Host":"bad","Authorization":"bad"}}).to_string().into_bytes()));
        }
        if enterprise {
            replies.insert(
                0,
                (
                    200,
                    json!({"token":key,"expires_at":4102444800_i64})
                        .to_string()
                        .into_bytes(),
                ),
            );
        }
        if renew {
            replies.insert(
                0,
                (
                    200,
                    json!({"access_token":if enterprise {"ghu_scoped_to_team"}else{&key},"refresh_token":if id == GITHUB_COPILOT_PROVIDER_ID {"ghr_rotated-secret"} else {"rotated-secret"},"expires_in":3600})
                        .to_string()
                        .into_bytes(),
                ),
            );
        }
        let server = local.serve_bytes(replies);
        let config:DirectModelProviderConfig=serde_json::from_value(json!({"kind":id,"model":model,"authSource":source,"stream":true,"systemPrompt":"Keep this prompt."})).unwrap();
        let tools = vec![ToolDefinition {
            name: "echo".into(),
            namespace: Some("oppi".into()),
            ..Default::default()
        }];
        let mut provider =
            model_provider(Some(config.clone()), vec![], tools.clone(), None).unwrap();
        let request = ModelRequest {
            images: Default::default(),
            thread_id: "thread-a".into(),
            turn_id: "turn".into(),
            input: "Try a tool".into(),
            history: vec![],
            continuation: 0,
        };
        let (tx, rx) = mpsc::sync_channel(10);
        let first = provider
            .next_step(&request, Some(&tx))
            .unwrap_or_else(|e| panic!("{id}/{model} {e:?}"));
        assert_eq!(first.known_token_delta, 15, "{id}");
        let d = &first.diagnostics[0].metadata;
        assert_eq!(d.get("authSource"), Some(&source.label()), "{id}");
        if config.auth_source.plan(id).is_some() {
            assert_eq!(
                d.get("billing").map(String::as_str),
                Some("subscription"),
                "{id}"
            );
            assert!(!d.contains_key("estimatedCostUsd"), "{id}");
        }
        assert_eq!(
            d.get("requestsRemaining").map(String::as_str),
            match id {
                "anthropic" => Some("99"),
                "openai" | "azure" => Some("77"),
                _ => None,
            }
        );
        assert_eq!(
            d.get("tokensRemaining").map(String::as_str),
            match id {
                "anthropic" => Some("12000"),
                "openai" | "azure" => Some("5000"),
                _ => None,
            }
        );
        assert_eq!(
            d.get("inputTokensRemaining").map(String::as_str),
            (id == "anthropic").then_some("8000")
        );
        assert_eq!(
            d.get("outputTokensRemaining").map(String::as_str),
            (id == "anthropic").then_some("4000")
        );
        assert_eq!(rx.try_iter().collect::<String>(), "Working", "{id}");
        assert_eq!(first.step.tool_calls.len(), 1, "{id}");
        let call = &first.step.tool_calls[0];
        let paused = provider.snapshot().unwrap().replay_snapshot("fixture-turn");
        if account {
            assert!(
                paused
                    .login_binding
                    .as_ref()
                    .is_some_and(|tag| !tag.is_empty()),
                "{id}"
            );
        }
        let wire = serde_json::to_string(&paused).unwrap();
        assert!(!wire.contains(&key), "{id}");
        let snapshot =
            DirectProviderResumeState::from_replay_snapshot(&serde_json::from_str(&wire).unwrap());
        assert_eq!(
            tool_call_from_provider_snapshot(&snapshot, &call.id).as_ref(),
            Some(call),
            "{id}"
        );
        let mut override_config = snapshot.config.clone();
        override_config.auth_source = AuthSource::Environment;
        assert!(
            model_provider(
                Some(override_config),
                vec![],
                tools.clone(),
                Some(snapshot.clone())
            )
            .is_err()
        );
        let mut resumed = model_provider(None, vec![], tools, Some(snapshot)).unwrap();
        resumed
            .observe_tool_result(
                call,
                &ToolResult {
                    call_id: call.id.clone(),
                    status: ToolResultStatus::Ok,
                    output: Some("fixture-reply".into()),
                    error: None,
                },
            )
            .unwrap();
        let last = resumed.next_step(&request, Some(&tx)).unwrap();
        assert!(last.step.final_response);
        assert_eq!(last.known_token_delta, 15);
        assert_eq!(rx.try_iter().collect::<String>(), "Finished");
        let mut sent = server.join().unwrap();
        if renew {
            let refresh = sent.remove(0);
            assert!(
                refresh.contains("refresh_token=renew-secret")
                    && !refresh.contains("Keep this prompt."),
                "{id}"
            );
            if enterprise {
                assert!(refresh.starts_with("POST /team.ghe.com/login/oauth/access_token "));
                let gateway = sent.remove(0);
                assert!(gateway.starts_with("GET /api.team.ghe.com/copilot_internal/v2/token "));
                assert!(gateway.contains("Bearer ghu_scoped_to_team"));
                assert!(sent.iter().all(|r| !r.contains("ghu_scoped_to_team")));
            }
        }
        assert!(
            sent.iter().all(|r| !r.contains("expired-secret")
                && !r.contains("renew-secret")
                && !r.contains("rotated-secret")),
            "{id}"
        );
        if id == "gitlab-duo" {
            assert!(
                sent[0].starts_with("POST /gitlab.com/api/v4/ai/third_party_agents/direct_access")
            );
            assert!(sent[0].contains(&key) && !sent[0].contains("Keep this prompt."));
        }
        for (index, request) in sent
            .iter()
            .skip(usize::from(id == "gitlab-duo"))
            .enumerate()
        {
            let (head, body) = request.split_once("\r\n\r\n").unwrap();
            if id == "gitlab-duo" {
                assert!(
                    head.contains("Bearer gateway-access")
                        && head.contains("x-gitlab-global-user-id: user")
                );
                assert!(
                    !request.contains(&key)
                        && !request.contains(": bad")
                        && !body.contains("duo-chat-")
                );
            } else {
                assert!(head.contains(&key) && !body.contains(&key), "{id}");
            }
            assert!(
                body.contains("oppi__echo") && body.contains("Keep this prompt."),
                "{id}"
            );
            if id == "github-copilot" {
                let path = match api {
                    ModelApi::Messages => "/v1/messages",
                    ModelApi::Responses => "/responses",
                    _ => "/chat/completions",
                };
                let host = if enterprise {
                    "copilot-api.team.ghe.com"
                } else {
                    "api.githubcopilot.com"
                };
                assert!(head.starts_with(&format!("POST /{host}{path} ")));
                assert!(
                    head.to_ascii_lowercase()
                        .contains("x-client-session-id: thread-a")
                );
                assert!(head.contains("Bearer ") && !head.contains("x-api-key"));
                assert_eq!(
                    head.contains("anthropic-version: 2023-06-01"),
                    api == ModelApi::Messages
                );
            }
            if id.starts_with("stepfun") {
                let base = PiProvider::find(id)
                    .unwrap()
                    .model(model)
                    .unwrap()
                    .base
                    .trim_start_matches("https://");
                assert!(
                    head.starts_with(&format!("POST /{base}/chat/completions ")),
                    "{id}"
                );
                assert!(head.contains(&format!("Bearer {key}")));
                assert!(!body.contains("max_completion_tokens"));
            }
            if matches!(id, "stencil" | "commandcode") {
                assert!(head.contains(&format!("Bearer {key}")) && !head.contains("x-api-key:"));
                if id == "commandcode" {
                    assert!(
                        head.to_ascii_lowercase()
                            .contains("commandcode-session-id: thread-a")
                    );
                }
            }
            if id == "cline-pass" {
                assert!(head.starts_with("POST /api.cline.bot/api/v1/chat/completions "));
                assert!(
                    head.to_ascii_lowercase()
                        .contains("x-response-format: openai")
                );
                assert!(!head.to_ascii_lowercase().contains("cline-sdk"));
                assert_eq!(
                    serde_json::from_str::<Value>(body).unwrap()["model"],
                    format!("cline-pass/{model}")
                );
            }
            if id == "firepass" {
                assert_eq!(
                    serde_json::from_str::<Value>(body).unwrap()["model"],
                    "accounts/fireworks/routers/kimi-fast-latest"
                );
            }
            if id == "coreweave" {
                assert!(head.contains("openai-project: oppi-team/coding"));
            }
            if id == "google" {
                assert_eq!(head.contains("x-goog-api-key:"), !account);
                assert_eq!(head.contains("authorization: Bearer "), account);
                assert_eq!(head.contains("x-goog-user-project: project-one"), account);
                assert!(head.contains(":streamGenerateContent?alt=sse"));
            }
            if id == "anthropic-aws" {
                assert!(
                    head.starts_with("POST /aws-external-anthropic.us-west-2.api.aws/v1/messages ")
                );
                assert!(head.contains("Bearer ") && !head.contains("x-api-key:"));
                assert!(head.contains("anthropic-workspace-id: wrkspc_01AWS"));
                assert!(head.contains("anthropic-version: 2026-10-21"));
            }
            if needs_account {
                assert!(head.contains("Bearer ") && !head.contains("x-api-key:"));
            }
            if id == "bedrock-mantle" && api == ModelApi::Messages {
                assert!(head.contains("/anthropic/v1/messages ") && head.contains("x-api-key:"));
                assert!(head.contains("anthropic-version: 2023-06-01"));
                assert!(body.contains("anthropic.claude-"));
            }
            if id == "anthropic-google" {
                assert!(head.starts_with("POST /claude.googleapis.com/v1/projects/project-one/locations/global/workspaces/wrkspc_01GCP/invoke/v1/messages "));
                assert!(
                    head.contains("anthropic-version: 2026-10-21")
                        && !head.contains("anthropic-workspace-id:")
                );
            }
            if id == "google-vertex" && needs_account {
                let payload: Value = serde_json::from_str(body).unwrap();
                assert!(head.starts_with(
                    "POST /aiplatform.googleapis.com/v1/projects/project-one/locations/global/"
                ));
                if api == ModelApi::Messages {
                    assert!(head.contains(&format!(
                        "/publishers/anthropic/models/{model}:streamRawPredict "
                    )));
                    assert!(!head.contains("anthropic-version:"));
                    assert_eq!(payload["anthropic_version"], "vertex-2023-10-16");
                    assert!(
                        payload.get("model").is_none() && payload.get("output_config").is_none()
                    );
                } else {
                    if model.contains('/') {
                        assert!(head.contains("/endpoints/openapi/chat/completions "));
                    } else {
                        assert!(head.contains(&format!(
                            "/publishers/mistralai/models/{model}:streamRawPredict "
                        )));
                    }
                    assert_eq!(payload["model"], model);
                }
            }
            if index == 1 {
                assert!(body.contains("fixture-reply"), "{id}");
                if api == ModelApi::Vertex {
                    assert!(body.contains("opaque") && body.contains("functionResponse"));
                }
                if api == ModelApi::Responses {
                    assert_eq!(body.matches("opaque-fixture").count(), 1, "{id}");
                    assert!(!body.contains("never-replay"));
                    let input = serde_json::from_str::<Value>(body).unwrap()["input"]
                        .as_array()
                        .unwrap()
                        .clone();
                    let n = input.iter().position(|v| v["type"] == "reasoning").unwrap();
                    assert_eq!(
                        input[n],
                        json!({"type":"reasoning","id":"rs_a","summary":[],"encrypted_content":"opaque-fixture"})
                    );
                    assert_eq!(input[n + 1]["type"], "function_call");
                }
            }
        }
        // A denied request must never fall back to another balance or echo the error body.
        let env_key = if id == "firepass" {
            "fpk_env_fixture".into()
        } else {
            format!("env_fixture_{id}_{api:?}")
        };
        if let Some(p) = PiProvider::find(id) {
            cloud::ENV.with(|e| e.borrow_mut().insert(p.spec().env.clone(), env_key.clone()));
        }
        let denied = local.serve(vec![(403, json!({"error":{"message":key}}))]);
        let error = first_step(config.clone()).expect_err("denial must stop");
        assert!(!error.message.contains(&key) && !error.message.contains(&env_key));
        let sent = denied.join().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(!sent[0].contains(&env_key));
        let revoke = (account && matches!(id, "openai" | "gitlab-duo" | "otari" | "kilo"))
            .then(|| local.serve(vec![(200, json!({}))]));
        remove(id, &source).unwrap();
        if let Some(server) = revoke {
            let removed = server.join().unwrap();
            assert!(
                removed[0].contains(if matches!(id, "openai" | "kilo") {
                    "rotated-secret"
                } else {
                    &key
                }),
                "{id}"
            );
        }
        assert!(!present(id, &source));
        assert!(first_step(config.clone()).is_err());
        if needs_account {
            for source in [
                AuthSource::SavedKey,
                AuthSource::KeyProfile("studio".into()),
                AuthSource::Environment,
            ] {
                assert!(check_destination(config.kind, &source, &config.model).is_err());
                assert!(
                    model_provider(
                        Some(DirectModelProviderConfig {
                            auth_source: source,
                            ..config.clone()
                        }),
                        vec![],
                        vec![],
                        None
                    )
                    .is_err()
                );
            }
            continue;
        }
        if !account && PiProvider::find(id).is_some() {
            let mut replies = vec![(200, reply(api, false))];
            if id == "gitlab-duo" {
                replies.insert(
                    0,
                    (
                        200,
                        json!({"token":"new-gateway","headers":{}})
                            .to_string()
                            .into_bytes(),
                    ),
                );
            }
            let server = local.serve_bytes(replies);
            let result = first_step(DirectModelProviderConfig {
                auth_source: AuthSource::Environment,
                ..config
            })
            .unwrap_or_else(|e| panic!("{id}/{model} {e:?}"));
            assert!(result.step.final_response);
            assert!(server.join().unwrap()[0].contains(&env_key), "{id}");
        }
    }
    for &id in BROWSER_ACCOUNTS
        .iter()
        .chain(DEVICE_ACCOUNTS)
        .chain(["anthropic"].iter())
    {
        assert!(
            account_routes.contains(id),
            "Missing account fixture for {id}"
        );
    }
    eprintln!(
        "Verified {runs} provider/transport/credential combinations including {} account providers",
        account_routes.len()
    );
}

#[test]
fn externally_managed_account_tokens_do_not_switch_to_api_keys() {
    let local = Local::new();
    for id in ["anthropic", "xai", "qwen-portal"] {
        let token = token_env(id).unwrap();
        let p = PiProvider::find(id).unwrap();
        let mut cfg = config(id, AuthSource::Token);
        if id == "xai" {
            cfg.model = "grok-build".into();
            assert!(check_destination(cfg.kind, &cfg.auth_source, &cfg.model).is_ok());
            assert!(check_destination(cfg.kind, &AuthSource::Environment, &cfg.model).is_err());
        }
        cfg.stream = true;
        cloud::ENV.with(|e| {
            e.borrow_mut()
                .insert(p.spec().env.clone(), "api-balance".into())
        });
        assert!(first_step(cfg.clone()).is_err());
        let access = if id == "anthropic" {
            cloud::ENV.with(|e| {
                e.borrow_mut()
                    .insert(token.into(), "sk-ant-api03-wrong-kind".into())
            });
            assert!(!present(id, &AuthSource::Token));
            "sk-ant-oat01-developer-fixture"
        } else {
            "account-token"
        };
        cloud::ENV.with(|e| e.borrow_mut().insert(token.into(), access.into()));
        if id == "anthropic" {
            let models = local.serve(vec![
                (200, json!({"data":[{"id":cfg.model}]})),
                (401, json!({})),
            ]);
            assert_eq!(
                provider_models(
                    DirectModelProviderKind::Catalog(p),
                    &AuthSource::Token,
                    None,
                    Duration::from_secs(2)
                )
                .unwrap()[0]
                    .id,
                cfg.model
            );
            assert!(
                provider_models(
                    DirectModelProviderKind::Catalog(p),
                    &AuthSource::Token,
                    None,
                    Duration::from_secs(2)
                )
                .is_err()
            );
            assert!(
                models
                    .join()
                    .unwrap()
                    .iter()
                    .all(|req| req.contains(access) && !req.contains("api-balance"))
            );
        }
        let api = p.models().next().unwrap().1.api;
        let server = local.serve_bytes(vec![(200, reply(api, false)), (401, b"{}".to_vec())]);
        assert_eq!(first_step(cfg.clone()).unwrap().known_token_delta, 15);
        assert!(first_step(cfg).is_err());
        for request in server.join().unwrap() {
            assert!(
                request.contains(&format!("Bearer {access}"))
                    && !request.contains("api-balance")
                    && !request.to_ascii_lowercase().contains("x-api-key:")
            );
        }
    }
}

#[test]
fn env_aliases_are_provider_specific_and_explicit_names_stay_pinned() {
    let _local = Local::new();
    for p in PiProvider::all() {
        for alias in &p.spec().aliases {
            let env = &AuthSource::Environment;
            cloud::ENV.with(|e| {
                e.borrow_mut()
                    .insert(alias.to_owned(), "fixture-alias".into())
            });
            assert_eq!(key_env(p), alias);
            assert!(catalog_connection(p, env, Some(&p.spec().env), &LoginPin::default()).is_err());
            cloud::ENV.with(|e| {
                e.borrow_mut()
                    .insert(p.spec().env.clone(), "fixture-primary".into())
            });
            assert_eq!(
                catalog_connection(p, env, None, &LoginPin::default())
                    .unwrap()
                    .0,
                "fixture-primary"
            );
            assert_eq!(
                catalog_connection(p, env, Some(alias), &LoginPin::default())
                    .unwrap()
                    .0,
                "fixture-alias"
            );
            assert!(
                catalog_connection(p, env, Some("OPPI_UNRELATED_API_KEY"), &LoginPin::default())
                    .is_err()
            );
            assert!(
                catalog_connection(p, &AuthSource::SavedKey, Some(alias), &LoginPin::default())
                    .is_err()
            );
            cloud::ENV.with(|e| {
                e.borrow_mut().remove(alias);
                e.borrow_mut().remove(&p.spec().env);
            });
        }
    }
}

#[test]
fn gemini_effort_uses_the_model_specific_wire_format() {
    assert_eq!(GEMINI_MODEL_CATALOG.first(), Some(&"gemini-helium"));
    for (model, effort, expected) in [
        ("gemini-2.5-pro", "high", json!({"thinkingBudget":32768})),
        (
            "gemini-2.5-flash-lite",
            "minimal",
            json!({"thinkingBudget":512}),
        ),
        ("gemini-4-neon", "xhigh", json!({"thinkingLevel":"XHIGH"})),
        (
            "gemini-4-carbon",
            "minimal",
            json!({"thinkingLevel":"MEDIUM"}),
        ),
        (
            "gemini-helium",
            "minimal",
            json!({"thinkingLevel":"MINIMAL"}),
        ),
        ("gemma-4-31b-it", "high", json!({"thinkingLevel":"HIGH"})),
    ] {
        let cfg=serde_json::from_value(json!({"kind":"google","model":model,"authSource":"saved-key","reasoningEffort":effort})).unwrap();
        let provider = OpenAiCompatibleModelProvider::new(cfg, vec![]);
        assert_eq!(
            structured::body(&provider, ModelApi::Vertex)["generationConfig"]["thinkingConfig"],
            expected,
            "{model}"
        );
    }
}

#[test]
fn cloud_logins_pin_billing_refresh_once_on_401_and_use_native_protocols() {
    let local = Local::new();
    for (id, api, origin) in [
        (
            "google",
            ModelApi::Vertex,
            "generativelanguage.googleapis.com/v1beta/models/",
        ),
        (
            "google-vertex",
            ModelApi::Vertex,
            "aiplatform.googleapis.com/v1/projects/project-one/",
        ),
        (
            "anthropic-google",
            ModelApi::Messages,
            "claude.googleapis.com/v1/projects/project-one/locations/global/workspaces/wrkspc_01GCP/invoke/v1/messages",
        ),
        (
            "snowflake",
            ModelApi::Messages,
            "org-account.snowflakecomputing.com/api/v2/cortex/v1/messages",
        ),
        (
            "kilo",
            ModelApi::Chat,
            "ai-gateway.kilo.ai/api/v1/chat/completions",
        ),
        ("radius", ModelApi::Radius, "radius.pi.dev/v1/messages"),
    ] {
        let mut responses = Vec::new();
        if id == "kilo" {
            responses.push((201,json!({"client_id":"https://uts.kiloapps.io/oauth/dcr/00000000-0000-4000-8000-000000000001"}).to_string().into_bytes()));
        } else if id == "radius" {
            responses.push((
                200,
                json!({"authorizationEndpoint":"https://radius.pi.dev/consent"})
                    .to_string()
                    .into_bytes(),
            ));
        }
        let mut renewal = json!({"access_token":"access-new","expires_in":3600});
        if matches!(id, "kilo" | "radius") {
            renewal["refresh_token"] = json!("rotated");
        }
        responses.extend([
            (200,json!({"access_token":"access-old","refresh_token":"refresh-one","expires_in":3600}).to_string().into_bytes()),
            (401,b"{}".to_vec()),
            (200,renewal.to_string().into_bytes()),
            (200,reply(api,true)),
        ]);
        if id == "kilo" {
            responses.push((200, b"{}".to_vec()));
        }
        let server = local.serve_bytes(responses);
        let flow = BrowserLogin::start(id, "demo", 45001).unwrap();
        assert!(
            flow.redirect_location()
                .contains("code_challenge_method=S256")
        );
        assert!(!flow.redirect_location().contains("fixture-client-secret"));
        let query = if id == "kilo" {
            "&iss=https://uts.kiloapps.io"
        } else {
            ""
        };
        let path = format!(
            "{}?code=abc&state={}{}",
            flow.redirect.path(),
            flow.state,
            query
        );
        let (_, source) = flow.finish(&path).unwrap().save().unwrap();
        if id == "kilo" {
            let p = PiProvider::find(id).unwrap();
            assert!(
                allowance::fetch(p, &source, None)
                    .err()
                    .unwrap()
                    .contains("--usage")
            );
        }
        let model = if id == "google" {
            "gemini-3-flash-preview"
        } else {
            &PiProvider::find(id).unwrap().spec().initial
        };
        let config: DirectModelProviderConfig = serde_json::from_value(
            json!({"kind":id,"model":model,"authSource":source,"stream":true}),
        )
        .unwrap();
        let mut provider = model_provider(
            Some(config.clone()),
            vec![],
            vec![ToolDefinition {
                name: "echo".into(),
                namespace: Some("oppi".into()),
                ..Default::default()
            }],
            None,
        )
        .unwrap();
        let request = ModelRequest {
            images: Default::default(),
            thread_id: "thread".into(),
            turn_id: "turn".into(),
            input: "Try".into(),
            history: vec![],
            continuation: 0,
        };
        let step = provider.next_step(&request, None).unwrap();
        assert_eq!(step.step.tool_calls.len(), 1);
        assert_eq!(step.known_token_delta, 15);
        assert_eq!(secret(&config, None).unwrap(), "access-new");
        if id.starts_with("google") || id == "anthropic-google" {
            let project = if id == "anthropic-google" {
                "ANTHROPIC_GOOGLE_CLOUD_PROJECT"
            } else {
                "GOOGLE_CLOUD_PROJECT"
            };
            cloud::ENV.with(|m| {
                m.borrow_mut()
                    .insert(project.into(), "another-project".into())
            });
            assert!(secret(&config, None).is_err());
            assert!(check_destination(config.kind, &source, &config.model).is_err());
            cloud::ENV.with(|m| m.borrow_mut().insert(project.into(), "project-one".into()));
        }
        remove(id, &source).unwrap();
        let requests = server.join().unwrap();
        let sent: Vec<_> = requests
            .iter()
            .filter(|r| r.starts_with(&format!("POST /{origin}")))
            .collect();
        assert_eq!(sent.len(), 2, "{id}");
        assert!(sent[0].contains("Bearer access-old") && sent[1].contains("Bearer access-new"));
        assert!(
            requests
                .iter()
                .any(|r| r.contains("refresh_token=refresh-one"))
        );
        if id == "kilo" {
            assert!(requests.last().unwrap().contains("token=rotated"));
        }
    }
}

#[test]
fn kilo_profile_permission_is_explicit_and_never_authenticates_inference() {
    let local = Local::new();
    let p = PiProvider::find("kilo").unwrap();
    let tokens = |generation: &str| {
        let issued = |scope: &str, access: &str, ttl: u32| {
            json!({
                "scope":scope, "audience":"kilo-gateway", "token_type":"Bearer",
                "access_token":format!("{access}-{generation}"), "expires_in":ttl
            })
        };
        json!({"access_token":format!("balance-{generation}"),"scope":KILO_PROFILE,
            "refresh_token":format!("refresh-{generation}"),
            "issued_tokens":[issued(KILO_PROFILE,"balance",600),issued(KILO_SCOPE,"model",3600)]})
    };
    let valid = tokens("one");
    assert!(kilo_tokens(&valid, false, &mut json!({})).is_err());
    for (field, invalid) in [
        ("audience", "other"),
        ("token_type", "Basic"),
        ("access_token", "model-one"),
        ("scope", KILO_SCOPE),
    ] {
        let mut bad = valid.clone();
        bad["issued_tokens"][0][field] = json!(invalid);
        assert!(kilo_tokens(&bad, true, &mut json!({})).is_err(), "{field}");
    }
    let bytes = |data: Value| data.to_string().into_bytes();
    let server = local.serve_bytes(vec![
        (201,bytes(json!({"client_id":"https://uts.kiloapps.io/oauth/dcr/00000000-0000-4000-8000-000000000001"}))),
        (200,bytes(valid)),
        (401,b"{}".to_vec()),
        (200,bytes(tokens("two"))),
        (200,bytes(json!({"account":{"email":"private@example.invalid"},"organization":{"id":"org","name":"private"},"balance":{"credits":14.25,"isDepleted":false}}))),
        (200,reply(ModelApi::Chat,true)),
        (429,bytes(json!({"error":"temporarily_unavailable"}))),
        (503,b"{}".to_vec()),
    ]);
    let flow = BrowserLogin::start_with_usage("kilo", "studio", 45001, true).unwrap();
    assert!(
        flow.authorize
            .query_pairs()
            .any(|(k, v)| k == "scope" && v == kilo_scope(true))
    );
    let path = format!(
        "{}?code=abc&state={}&iss=https://uts.kiloapps.io",
        flow.redirect.path(),
        flow.state
    );
    let (_, source) = flow.finish(&path).unwrap().save().unwrap();
    let data = read_store(&storage_path()).unwrap();
    assert!(
        data["accounts"]["kilo"]["studio"]["expires"]
            .as_i64()
            .unwrap()
            <= now_millis_i64() + 600_000
    );
    assert!(!allowance::supported("kilo", &AuthSource::SavedKey));
    assert!(allowance::fetch(p, &AuthSource::SavedKey, None).is_err());
    let usage = allowance::fetch(p, &source, None).unwrap();
    assert_eq!(
        usage.details,
        [("Kilo · organization".into(), "14.25 credits".into())]
    );
    let cfg: DirectModelProviderConfig = serde_json::from_value(
        json!({"kind":"kilo","model":p.spec().initial,"authSource":source,"stream":true}),
    )
    .unwrap();
    let step = first_step(cfg.clone()).unwrap();
    assert_eq!(step.step.tool_calls.len(), 1);
    assert_eq!(step.known_token_delta, 15);
    assert!(
        secret(&cfg, Some("model-two"))
            .unwrap_err()
            .message
            .contains("Wait")
    );
    assert_eq!(secret(&cfg, None).unwrap(), "model-two");
    assert!(secret(&cfg, Some("model-two")).is_err());
    assert!(!present("kilo", &source));
    assert!(secret(&cfg, None).is_err());
    let requests = server.join().unwrap();
    for (i, key) in [(2, "balance-one"), (4, "balance-two")] {
        assert!(requests[i].starts_with("GET /ai-gateway.kilo.ai/api/v1/profile "));
        assert!(requests[i].contains(&format!("Bearer {key}")) && !requests[i].contains("model-"));
    }
    assert!(requests[5].contains("Bearer model-two") && !requests[5].contains("balance-"));
    assert!(requests[5].starts_with("POST /ai-gateway.kilo.ai/api/v1/chat/completions "));
    assert!(requests[3].contains("refresh_token=refresh-one"));
    assert!(
        requests[6..]
            .iter()
            .all(|r| r.contains("refresh_token=refresh-two"))
    );
}

fn first_step(cfg: DirectModelProviderConfig) -> Result<ModelProviderStep, RuntimeError> {
    let mut provider = model_provider(
        Some(cfg),
        vec![],
        vec![ToolDefinition {
            name: "echo".into(),
            namespace: Some("oppi".into()),
            ..Default::default()
        }],
        None,
    )?;
    provider.next_step(
        &ModelRequest {
            images: Default::default(),
            thread_id: "thread".into(),
            turn_id: "turn".into(),
            input: "Try".into(),
            history: vec![],
            continuation: 0,
        },
        None,
    )
}
#[test]
fn google_cloud_variable_aliases_use_the_canonical_project_and_location_first() {
    let _local = Local::new();
    cloud::ENV.with(|m| {
        let mut env = m.borrow_mut();
        env.insert("GCP_PROJECT".into(), "alt-project".into());
        env.insert("GOOGLE_VERTEX_LOCATION".into(), "us-east5".into());
        env.insert("VERTEX_LOCATION".into(), "us-west1".into());
    });
    assert_eq!(cloud::project(cloud::setting).unwrap(), "project-one");
    assert_eq!(cloud::location(cloud::setting).unwrap(), "global");
    cloud::ENV.with(|m| {
        let mut env = m.borrow_mut();
        env.remove("GOOGLE_CLOUD_PROJECT");
        env.remove("GOOGLE_CLOUD_LOCATION");
    });
    assert_eq!(cloud::project(cloud::setting).unwrap(), "alt-project");
    assert_eq!(cloud::location(cloud::setting).unwrap(), "us-east5");
    cloud::ENV.with(|m| m.borrow_mut().remove("GOOGLE_VERTEX_LOCATION"));
    assert_eq!(cloud::location(cloud::setting).unwrap(), "us-west1");
}

#[test]
fn cloud_profiles_pin_credentials_and_billing_across_workers_and_refresh() {
    let local = Local::new();
    let source = AuthSource::parse("cloud:studio").unwrap();
    assert_eq!(source.label(), "cloud:studio");
    assert_eq!(json!(source), json!({"cloud-profile":"studio"}));
    assert!(AuthSource::parse("cloud:../file").is_err());
    let file = local.root.join("studio credentials.json");
    let other = local.root.join("ambient.json");
    for (path, secret) in [(&file, "studio-secret"), (&other, "ambient-secret")] {
        fs::write(path,json!({"type":"authorized_user","client_id":"test-app","client_secret":secret,"refresh_token":"studio-private"}).to_string()).unwrap();
    }
    cloud::ENV.with(|e| {
        e.borrow_mut().extend([
            ("AWS_ACCESS_KEY_ID".into(), "AKIDAMBIENT".into()),
            ("AWS_SECRET_ACCESS_KEY".into(), "ambient-secret".into()),
            (
                "GOOGLE_APPLICATION_CREDENTIALS".into(),
                other.to_string_lossy().to_string(),
            ),
        ])
    });
    assert!(
        save_cloud_profile(
            "google",
            "studio",
            &["cloud-one".into(), "relative.json".into()]
        )
        .is_err()
    );
    assert!(
        save_cloud_profile(
            "google",
            "studio",
            &["cloud-one".into(), "https://external.invalid/file".into()]
        )
        .is_err()
    );
    assert!(save_cloud_profile("amazon-bedrock", "studio", &["us-west-2/?".into()]).is_err());
    assert!(save_cloud_profile("anthropic", "studio", &[]).is_err());
    let aws = "anthropic-aws";
    assert!(
        save_cloud_profile(
            aws,
            "studio",
            &["us-east-1".into(), "not-a-workspace".into()]
        )
        .is_err()
    );
    save_cloud_profile(
        aws,
        "studio",
        &["us-east-1".into(), "wrkspc_02Profile".into()],
    )
    .unwrap();
    let mut cfg = config(aws, source.clone());
    cfg.stream = true;
    let server = local.serve_bytes(vec![
        (
            200,
            json!({"data":[],"has_more":true,"last_id":"claude-sonnet-5"})
                .to_string()
                .into_bytes(),
        ),
        (
            200,
            json!({"data":[{"id":cfg.model}]}).to_string().into_bytes(),
        ),
        (200, reply(ModelApi::Messages, true)),
        (403, b"{}".to_vec()),
    ]);
    assert_eq!(
        provider_models(cfg.kind, &source, None, Duration::from_secs(3)).unwrap()[0].id,
        cfg.model
    );
    assert_eq!(first_step(cfg.clone()).unwrap().step.tool_calls.len(), 1);
    assert!(first_step(cfg).is_err());
    let sent = server.join().unwrap();
    assert!(sent[1].contains("after_id=claude-sonnet-5"));
    for r in sent {
        assert!(r.contains("/aws-external-anthropic.us-east-1.api.aws/v1/"));
        assert!(
            r.contains("Credential=AKIDPROFILE/")
                && r.contains("/us-east-1/aws-external-anthropic/")
        );
        assert!(r.contains("anthropic-workspace-id: wrkspc_02Profile"));
        let signed = r
            .split_once("SignedHeaders=")
            .unwrap()
            .1
            .split(',')
            .next()
            .unwrap();
        for header in ["anthropic-workspace-id", "anthropic-version", "host"] {
            assert!(signed.split(';').any(|name| name == header));
        }
        assert_eq!(
            signed.split(';').any(|name| name == "content-type"),
            r.starts_with("POST ")
        );
        assert!(!r.contains("wrkspc_01AWS") && !r.contains("AKIDAMBIENT"));
    }
    remove(aws, &source).unwrap();
    for id in ["amazon-bedrock", "bedrock-mantle"] {
        let mut cfg = config(id, source.clone());
        cfg.stream = true;
        let api = cfg.kind.catalog_model(&cfg.model).unwrap().api;
        assert!(first_step(cfg.clone()).is_err());
        save_cloud_profile(id, "studio", &["us-east-1".into()]).unwrap();
        assert!(save_cloud_profile(id, "studio", &["us-west-2".into()]).is_err());
        assert_eq!(
            billing_target(id, &source).unwrap(),
            "AWS profile studio · us-east-1"
        );
        let server = local.serve_bytes(vec![(200, reply(api, true)), (403, b"{}".to_vec())]);
        assert_eq!(first_step(cfg.clone()).unwrap().step.tool_calls.len(), 1);
        assert!(first_step(cfg.clone()).is_err());
        for req in server.join().unwrap() {
            assert!(req.contains("Credential=AKIDPROFILE/") && req.contains("/us-east-1/"));
            assert!(!req.contains("AKIDAMBIENT") && !req.contains("test-profile-secret"));
        }
        if id == "bedrock-mantle" {
            let selected = "anthropic.claude-sonnet-5";
            let data = json!({"data":[{"id":cfg.model,"status":"unavailable"},{"id":selected,"status":"available"}]});
            let server = local.serve_bytes(vec![
                (200, data.to_string().into_bytes()),
                (200, reply(ModelApi::Messages, true)),
            ]);
            let rows = provider_models(cfg.kind, &source, None, Duration::from_secs(2)).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, selected);
            cfg.model = rows[0].id.clone();
            assert_eq!(first_step(cfg.clone()).unwrap().known_token_delta, 15);
            let sent = server.join().unwrap();
            assert!(sent[0].starts_with("GET /bedrock-mantle.us-east-1.api.aws/v1/models "));
            assert!(
                sent[1]
                    .starts_with("POST /bedrock-mantle.us-east-1.api.aws/anthropic/v1/messages ")
            );
            assert!(
                sent[1]
                    .to_lowercase()
                    .contains("anthropic-version: 2023-06-01")
            );
            for r in sent {
                assert!(
                    r.contains("Credential=AKIDPROFILE/")
                        && r.contains("/us-east-1/bedrock-mantle/")
                );
            }
        }
        let missing = AuthSource::CloudProfile("absent".into());
        save_cloud_profile(id, "absent", &["us-west-2".into()]).unwrap();
        cfg.auth_source = missing.clone();
        assert!(first_step(cfg).is_err());
        remove(id, &missing).unwrap();
    }
    for id in ["google", "google-vertex", "anthropic-google"] {
        let mut values = vec!["studio-project".to_owned()];
        if id == "google-vertex" {
            values.push("us-east5".into());
        }
        if id == "anthropic-google" {
            values.push("wrkspc_02Saved".into());
        }
        values.push(file.to_str().unwrap().into());
        save_cloud_profile(id, "studio", &values).unwrap();
        let mut cfg: DirectModelProviderConfig = if id == "google" {
            serde_json::from_value(
                json!({"kind":id,"model":"gemini-3-flash-preview","authSource":source}),
            )
            .unwrap()
        } else {
            config(id, source.clone())
        };
        cfg.stream = true;
        assert!(
            billing_target(id, &source)
                .unwrap()
                .contains("studio-project")
        );
        assert!(!json!(cfg).to_string().contains("credentials.json"));
        let token = |value: &str| {
            json!({"access_token":value,"expires_in":3600})
                .to_string()
                .into_bytes()
        };
        let server = local.serve_bytes(vec![
            (200, token("studio-access")),
            (401, b"{}".to_vec()),
            (200, token("studio-rotated")),
            (
                200,
                reply(
                    if id == "anthropic-google" {
                        ModelApi::Messages
                    } else {
                        ModelApi::Vertex
                    },
                    true,
                ),
            ),
        ]);
        assert_eq!(first_step(cfg.clone()).unwrap().known_token_delta, 15);
        let sent = server.join().unwrap();
        for index in [0, 2] {
            assert!(sent[index].contains("client_secret=studio-secret"));
            assert!(!sent[index].contains("ambient-secret"));
            let inference = &sent[index + 1];
            assert!(inference.contains("studio-project") && !inference.contains("project-one"));
            if id == "anthropic-google" {
                assert!(
                    inference.contains("/workspaces/wrkspc_02Saved/invoke/v1/messages")
                        && !inference.contains("wrkspc_01GCP")
                );
            }
            if id == "google-vertex" {
                assert!(inference.contains("/locations/us-east5/"));
            }
        }
        assert!(sent[3].contains("Bearer studio-rotated"));
        let mut ambient = cfg.clone();
        ambient.auth_source = AuthSource::Cloud;
        let server = local.serve_bytes(vec![(200, token(&format!("ambient-{id}")))]);
        assert_eq!(secret(&ambient, None).unwrap(), format!("ambient-{id}"));
        assert!(server.join().unwrap()[0].contains("ambient-secret"));
        assert_eq!(secret(&cfg, None).unwrap(), "studio-rotated");
        if id == "google" {
            let data =
                json!({"models":[{"name":format!("models/{}",cfg.model),"inputTokenLimit":34567}]});
            let server = local.serve_bytes(vec![
                (401, b"{}".to_vec()),
                (200, token("profile-list-fresh")),
                (200, data.to_string().into_bytes()),
            ]);
            let models = provider_models(cfg.kind, &source, None, Duration::from_secs(2)).unwrap();
            assert_eq!(models[0].context_window, Some(34567));
            let sent = server.join().unwrap();
            assert!(sent[0].contains("Bearer studio-rotated"));
            assert!(sent[1].contains("client_secret=studio-secret"));
            assert!(
                sent[2].contains("Bearer profile-list-fresh") && sent[2].contains("studio-project")
            );
        }
        assert_eq!(secret(&ambient, None).unwrap(), format!("ambient-{id}"));
        fs::rename(&file, file.with_extension("hidden")).unwrap();
        assert!(first_step(cfg).is_err());
        fs::rename(file.with_extension("hidden"), &file).unwrap();
    }
    assert_eq!(saved_sources().unwrap().len(), 5);
    let data = read_store(&storage_path()).unwrap().to_string();
    assert!(!data.contains("studio-secret") && !data.contains("studio-private"));
    for (id, account, _) in saved_sources().unwrap() {
        assert_eq!(account, source);
        remove(&id, &account).unwrap();
        assert!(!present(&id, &account));
    }
    assert!(file.is_file());
    assert!(saved_sources().unwrap().is_empty());
}

#[test]
fn cloud_credentials_never_fall_back_to_keys_and_retry_only_once() {
    let local = Local::new();
    let adc = local.root.join("application_default_credentials.json");
    fs::write(&adc,json!({"type":"authorized_user","client_id":"test-app","client_secret":"test-secret","refresh_token":"private-refresh"}).to_string()).unwrap();
    cloud::ENV.with(|m| {
        m.borrow_mut().extend([
            (
                "GOOGLE_APPLICATION_CREDENTIALS".into(),
                adc.to_string_lossy().to_string(),
            ),
            ("AZURE_TENANT_ID".into(), "test-tenant".into()),
            ("AZURE_CLIENT_ID".into(), "test-app".into()),
            ("AZURE_CLIENT_SECRET".into(), "test-secret".into()),
            ("AWS_REGION".into(), "us-west-2".into()),
            ("AWS_ACCESS_KEY_ID".into(), "AKIDEXAMPLE".into()),
            ("AWS_SECRET_ACCESS_KEY".into(), "fake-aws-secret".into()),
            ("AWS_SESSION_TOKEN".into(), "test-session".into()),
        ])
    });
    for id in CLOUD_PROVIDERS {
        if *id == "anthropic" {
            continue;
        }
        let mut cfg = if *id == "google" {
            serde_json::from_value(
                json!({"kind":"google","model":"gemini-3-flash-preview","authSource":"cloud"}),
            )
            .unwrap()
        } else {
            config(id, AuthSource::Cloud)
        };
        cfg.stream = true;
        let api = cfg
            .kind
            .catalog_model(&cfg.model)
            .map_or(ModelApi::Vertex, |s| s.api);
        if *id == "anthropic-google" {
            assert!(save_key(id, "unrelated-secret").is_err());
        } else {
            save_key(id, "unrelated-secret").unwrap();
        }
        assert!(present(id, &AuthSource::Cloud));
        let aws = matches!(*id, "amazon-bedrock" | "bedrock-mantle" | "anthropic-aws");
        let mut responses = Vec::new();
        if !aws {
            for key in ["old", "new"] {
                responses.push((
                    200,
                    json!({"access_token":format!("cloud-{key}"),"expires_in":3600})
                        .to_string()
                        .into_bytes(),
                ));
                if key == "old" {
                    responses.push((401, b"{}".to_vec()));
                }
            }
        }
        responses.push((200, reply(api, true)));
        let server = local.serve_bytes(responses);
        let step = first_step(cfg).unwrap();
        assert_eq!(step.step.tool_calls.len(), 1);
        assert_eq!(step.known_token_delta, 15);
        let requests = server.join().unwrap();
        let inference = requests.last().unwrap();
        assert!(
            !inference.contains("unrelated-secret")
                && !inference.contains("test-secret")
                && !inference.contains("private-refresh")
        );
        if aws {
            let service = match *id {
                "amazon-bedrock" => "bedrock",
                "anthropic-aws" => "aws-external-anthropic",
                _ => "bedrock-mantle",
            };
            assert!(inference.contains("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/"));
            assert!(inference.contains(&format!("/us-west-2/{service}/aws4_request")));
            assert!(inference.contains("test-session") && !inference.contains("fake-aws-secret"));
        } else {
            assert!(
                requests[0].contains("client_secret=test-secret")
                    && requests[0].contains("client_id=test-app")
            );
            assert!(
                requests[1].contains("Bearer cloud-old") && inference.contains("Bearer cloud-new")
            );
            if matches!(*id, "azure" | "anthropic-foundry") {
                if *id == "anthropic-foundry" {
                    assert!(
                        requests[0].contains("ai.azure.com")
                            && !requests[0].contains("cognitiveservices")
                    );
                    assert!(
                        inference
                            .contains("my-foundry.services.ai.azure.com/anthropic/v1/messages")
                    );
                }
                assert!(
                    requests[0].contains("grant_type=client_credentials")
                        && !inference.contains("api-key:")
                );
            } else {
                assert!(
                    requests[0].contains("grant_type=refresh_token")
                        && inference.contains("project-one")
                );
            }
        }
    }
    for bad in [
        json!({"type":"external_account","credential_source":{"executable":{"command":"forbidden"}}}),
        json!({"type":"authorized_user","token_uri":"https://other.invalid/token"}),
        json!({"type":"service_account","client_email":"a@b","private_key":"broken"}),
    ] {
        fs::write(&adc, bad.to_string()).unwrap();
        assert!(secret(&config("google-vertex", AuthSource::Cloud), None).is_err());
    }
}
#[test]
fn projected_cloud_identities_rotate_files_and_reject_ambiguous_sources() {
    let local = Local::new();
    let adc = local.root.join("credentials.json");
    let file = local.root.join("projected.jwt");
    cloud::ENV.with(|e| {
        e.borrow_mut().extend([
            (
                "GOOGLE_APPLICATION_CREDENTIALS".into(),
                adc.to_string_lossy().to_string(),
            ),
            ("AZURE_TENANT_ID".into(), "tenant".into()),
            ("AZURE_CLIENT_ID".into(), "client".into()),
            (
                "AZURE_FEDERATED_TOKEN_FILE".into(),
                file.to_string_lossy().to_string(),
            ),
        ])
    });
    let mut credential = json!({"type":"external_account",
        "token_url":"https://sts.googleapis.com/v1/token",
        "subject_token_type":"urn:ietf:params:oauth:token-type:jwt",
        "audience":"//iam.googleapis.com/projects/123/locations/global/workloadIdentityPools/ci/providers/example",
        "credential_source":{"file":file}});
    fs::write(&adc, credential.to_string()).unwrap();
    for (id, field) in [
        ("azure", "client_assertion"),
        ("google-vertex", "subject_token"),
    ] {
        let cfg = config(id, AuthSource::Cloud);
        for value in ["old", "new"] {
            let jwt = format!("projected.{id}.{value}");
            fs::write(&file, format!("{jwt}\n")).unwrap();
            let response = json!({"access_token":format!("cloud-{value}"),"expires_in":3600});
            let server = local.serve_bytes(vec![(200, response.to_string().into_bytes())]);
            assert_eq!(secret(&cfg, None).unwrap(), format!("cloud-{value}"));
            let req = &server.join().unwrap()[0];
            assert!(req.contains(&format!("{field}={jwt}")) && !req.contains("client_secret"));
            assert!(req.contains(if id == "azure" {
                "client_assertion_type="
            } else {
                "token-exchange"
            }));
        }
    }
    cloud::ENV.with(|e| {
        e.borrow_mut()
            .insert("AZURE_CLIENT_SECRET".into(), "ambiguous".into())
    });
    assert!(secret(&config("azure", AuthSource::Cloud), None).is_err());
    credential["credential_source"]["format"] =
        json!({"type":"json","subject_token_field_name":"id_token"});
    fs::write(
        &file,
        r#"{"id_token":"jwt.from.json","other":"never.shared.value"}"#,
    )
    .unwrap();
    fs::write(&adc, credential.to_string()).unwrap();
    let cfg = config("google-vertex", AuthSource::Cloud);
    let server = local.serve_bytes(vec![(
        200,
        br#"{"access_token":"federated","expires_in":200}"#.to_vec(),
    )]);
    assert_eq!(secret(&cfg, None).unwrap(), "federated");
    let req = &server.join().unwrap()[0];
    assert!(req.contains("subject_token=jwt.from.json") && !req.contains("never.shared"));
    for (key, value) in [
        ("token_url", json!("https://example.invalid/")),
        (
            "service_account_impersonation_url",
            json!("https://example.invalid/"),
        ),
        (
            "credential_source",
            json!({"file":file,"executable":{"command":"forbidden"}}),
        ),
        ("credential_source", json!({"file":"relative.txt"})),
        ("audience", json!("projects/bad")),
    ] {
        let mut bad = credential.clone();
        bad[key] = value;
        fs::write(&adc, bad.to_string()).unwrap();
        assert!(secret(&cfg, None).is_err());
    }
}

#[test]
fn google_delegation_is_scoped_renewable_and_pinned_to_the_linked_service_account() {
    let local = Local::new();
    let adc = local.root.join("studio.json");
    let file = local.root.join("identity.jwt");
    fs::write(&file, "workload.token.value").unwrap();
    let target = "https://iamcredentials.googleapis.com/v1/projects/-/serviceAccounts/agent@studio.iam.gserviceaccount.com:generateAccessToken";
    let external = json!({"type":"external_account",
        "token_url":"https://sts.googleapis.com/v1/token",
        "subject_token_type":"urn:ietf:params:oauth:token-type:jwt",
        "audience":"//iam.googleapis.com/projects/123/locations/global/workloadIdentityPools/ci/providers/example",
        "credential_source":{"file":file},
        "service_account_impersonation_url":target,
        "service_account_impersonation":{"token_lifetime_seconds":900}});
    let installed = json!({"type":"impersonated_service_account","delegates":[],
        "service_account_impersonation_url":target,
        "source_credentials":{"type":"authorized_user","client_id":"test-app","client_secret":"studio-secret","refresh_token":"studio-renewal"}});
    let save = |name: &str| {
        save_cloud_profile(
            "google-vertex",
            name,
            &[
                "studio-project".into(),
                "us-east5".into(),
                adc.to_string_lossy().to_string(),
            ],
        )
    };
    let source = AuthSource::CloudProfile("studio".to_owned());
    let mut cfg = config("google-vertex", source.clone());
    cfg.stream = true;
    fs::write(&adc, external.to_string()).unwrap();
    save("studio").unwrap();
    assert!(
        billing_target("google-vertex", &source)
            .unwrap()
            .ends_with("delegated")
    );
    let token = || {
        (
            200,
            br#"{"access_token":"source-only","expires_in":3600,"token_type":"Bearer"}"#.to_vec(),
        )
    };
    let delegated = |name: &str| {
        (
            200,
            json!({"accessToken":name,"expireTime":"2099-12-27T00:02:03.123Z"})
                .to_string()
                .into_bytes(),
        )
    };
    for (profile, expected, lifetime) in [
        (&external, "subject_token=workload.token.value", "900s"),
        (&installed, "refresh_token=studio-renewal", "3600s"),
    ] {
        fs::write(&adc, profile.to_string()).unwrap();
        let server = local.serve_bytes(vec![
            token(),
            delegated("first-token"),
            (401, b"{}".to_vec()),
            token(),
            delegated("next-token"),
            (200, reply(ModelApi::Vertex, true)),
        ]);
        assert_eq!(first_step(cfg.clone()).unwrap().known_token_delta, 15);
        let sent = server.join().unwrap();
        for i in [0, 3] {
            assert!(sent[i].contains(expected));
            assert!(sent[i + 1].starts_with(&format!(
                "POST /{} ",
                target.strip_prefix("https://").unwrap()
            )));
            assert!(sent[i + 1].contains("Bearer source-only") && sent[i + 1].contains(lifetime));
            assert!(sent[i + 1].contains("https://www.googleapis.com/auth/cloud-platform"));
            assert!(
                !sent[i + 1].contains("studio-renewal") && !sent[i + 1].contains("workload.token")
            );
            assert!(sent[i + 2].contains("studio-project") && !sent[i + 2].contains("source-only"));
        }
        assert!(sent[2].contains("Bearer first-token") && sent[5].contains("Bearer next-token"));
        assert_eq!(secret(&cfg, None).unwrap(), "next-token");
    }
    for bad in [
        (403, br#"{"error":"source-only"}"#.to_vec()),
        (
            200,
            br#"{"accessToken":"expired","expireTime":"1990-01-01T00:00:00Z"}"#.to_vec(),
        ),
        (
            200,
            br#"{"accessToken":"invalid","expireTime":"not a date"}"#.to_vec(),
        ),
    ] {
        let server = local.serve_bytes(vec![token(), bad]);
        let error = secret(&cfg, Some("next-token")).unwrap_err();
        assert!(!error.message.contains("source-only"));
        server.join().unwrap();
    }
    let mut altered = installed.clone();
    altered["service_account_impersonation_url"] = json!(target.replace("agent@", "other@"));
    fs::write(&adc, altered.to_string()).unwrap();
    assert!(secret(&cfg, None).unwrap_err().message.contains("relink"));
    for (field, value) in [
        (
            "service_account_impersonation_url",
            json!(target.replace("googleapis.com", "googleapis.com.other.invalid")),
        ),
        (
            "service_account_impersonation_url",
            json!(target.replace("agent@", "../agent@")),
        ),
        (
            "service_account_impersonation_url",
            json!(format!("{target}?token=bad")),
        ),
        (
            "service_account_impersonation",
            json!({"token_lifetime_seconds":1}),
        ),
        ("delegates", json!(["foreign-service"])),
        ("source_credentials", external),
    ] {
        let mut bad = installed.clone();
        bad[field] = value;
        fs::write(&adc, bad.to_string()).unwrap();
        assert!(save("rejected").is_err());
    }
}

#[test]
fn otari_budgets_only_use_the_selected_keys_region_and_access() {
    let local = Local::new();
    let p = PiProvider::find("otari").unwrap();
    let lookup = |source: &AuthSource| allowance::fetch(p, source, None);
    save_key_with_fields("otari", "eu-private", &["eu".to_string()]).unwrap();
    cloud::ENV.with(|e| {
        e.borrow_mut().extend([
            ("OTARI_REGION".into(), "us".into()),
            ("OTARI_API_KEY".into(), "us-private".into()),
        ])
    });
    let server=local.serve(vec![
        (200,json!({"budgets_enforced":true,"remaining_usd":0.19,"limits":[{"provider":"private-tenant","used_usd":0.31}]})),
        (200,json!({"budgets_enforced":false,"remaining_usd":null})),
        (200,json!({"budgets_enforced":true,"remaining_usd":null})),
        (403,json!({"message":"eu-private"})),
        (200,json!({"budgets_enforced":true,"remaining_usd":"NaN"})),
    ]);
    let saved = AuthSource::SavedKey;
    assert!(allowance::supported("otari", &saved));
    let quota = lookup(&saved).unwrap();
    assert_eq!(
        quota.details,
        [("Otari · USD left".into(), "$0.1900".into())]
    );
    assert_eq!(
        lookup(&AuthSource::Environment).unwrap().details[0].1,
        "Not enforced"
    );
    assert_eq!(lookup(&saved).unwrap().details[0].1, "No shared USD cap");
    assert!(lookup(&saved).is_err_and(|e| e.contains("usage:read") && !e.contains("eu-private")));
    assert!(lookup(&saved).is_err());
    for (i, r) in server.join().unwrap().iter().enumerate() {
        let (origin, key, unused) = if i == 1 {
            ("api.otari.ai", "us-private", "eu-private")
        } else {
            ("eu.api.otari.ai", "eu-private", "us-private")
        };
        assert!(r.starts_with(&format!("GET /{origin}/api/v1/key/budget ")));
        assert!(r.contains(&format!("Bearer {key}")) && !r.contains(unused));
    }
}

#[test]
fn otari_workspace_key_is_bound_to_the_approved_issuer_and_revoked_there() {
    let local = Local::new();
    cloud::ENV.with(|e| e.borrow_mut().insert("OTARI_REGION".into(), "eu".into()));
    let login = || BrowserLogin::start("otari", "studio", 40300).unwrap();
    let first = login();
    let wrong = format!(
        "/oauth/callback?state={}&code=abc&iss=https://api.otari.ai",
        first.state
    );
    assert!(first.finish(&wrong).is_err());
    let limited = login();
    let callback = format!(
        "/oauth/callback?state={}&code=abc&iss=https://eu.api.otari.ai",
        limited.state
    );
    let server=local.serve(vec![
        (200,json!({"token_type":"Bearer","access_token":"read-only","scope":"usage:read","refresh_token":"mcp"})),
        (200,json!({})),
    ]);
    assert!(
        limited
            .finish(&callback)
            .is_err_and(|e| e.contains("inference:run"))
    );
    assert!(server.join().unwrap()[1].contains("token=read-only"));
    assert!(!present("otari", &AuthSource::Account("studio".into())));
    let flow = login();
    assert_eq!(flow.client, "http://127.0.0.1:40300");
    assert!(
        flow.redirect_location()
            .starts_with("https://eu.api.otari.ai/api/v1/oauth/apps/authorize?")
    );
    let path = format!(
        "/oauth/callback?state={}&code=abc&iss=https://eu.api.otari.ai",
        flow.state
    );
    let server=local.serve_bytes(vec![
        (200,json!({"token_type":"Bearer","access_token":"workspace-key","scope":"inference:run usage:read","manage_url":"https://untrusted.invalid"}).to_string().into_bytes()),
        (200,json!({"budgets_enforced":true,"remaining_usd":0}).to_string().into_bytes()),
        (200,reply(ModelApi::Chat,true)),(401,b"{}".to_vec()),(200,vec![]),
    ]);
    let (_, source) = flow.finish(&path).unwrap().save().unwrap();
    let mut cfg = config("otari", source.clone());
    cfg.stream = true;
    let quota = || allowance::fetch(PiProvider::find("otari").unwrap(), &source, None);
    assert_eq!(quota().unwrap().details[0].1, "$0.0000");
    assert_eq!(first_step(cfg.clone()).unwrap().step.tool_calls.len(), 1);
    assert!(
        first_step(cfg.clone())
            .err()
            .unwrap()
            .message
            .contains("otari studio --force")
    );
    cloud::ENV.with(|e| e.borrow_mut().remove("OTARI_REGION"));
    assert!(secret(&cfg, None).is_err());
    assert!(quota().is_err());
    remove("otari", &source).unwrap();
    let mut requests = server.join().unwrap();
    let budget = requests.remove(1);
    assert!(
        budget.starts_with("GET /eu.api.otari.ai/api/v1/key/budget ")
            && budget.contains("Bearer workspace-key")
    );
    assert!(
        requests
            .iter()
            .all(|r| r.starts_with("POST /eu.api.otari.ai/api/v1/"))
    );
    assert!(requests[0].contains("code_verifier=") && requests[1].contains("Bearer workspace-key"));
    assert!(
        requests[3].contains("/oauth/apps/revoke") && requests[3].contains("token=workspace-key")
    );
}

#[test]
fn gitlab_and_stencil_require_a_registered_callback_and_rotate_their_own_tokens() {
    let local = Local::new();
    for (id, host) in [("gitlab-duo", "gitlab.com"), ("stencil", "auth.stencil.so")] {
        assert!(BrowserLogin::start(id, "dev", callback_port(id)).is_err());
        cloud::ENV.with(|e| {
            e.borrow_mut()
                .insert(registration(id).unwrap().to_owned(), "oppi-test".into())
        });
        let mut replies = vec![
            (
                200,
                json!({"access_token":"original","refresh_token":"first","expires_in":300}),
            ),
            (
                200,
                json!({"access_token":"new","refresh_token":"second","expires_in":300}),
            ),
        ];
        if id == "gitlab-duo" {
            replies.push((200, json!({})));
        }
        let server = local.serve(replies);
        let flow = BrowserLogin::start(id, "dev", callback_port(id)).unwrap();
        assert!(
            flow.redirect_location()
                .starts_with(&format!("https://{host}/oauth/authorize?"))
        );
        assert!(
            flow.redirect_location().contains("client_id=oppi-test")
                && flow
                    .redirect_location()
                    .contains("code_challenge_method=S256")
        );
        let path = format!("/callback?state={}&code=abc", flow.state);
        let (_, source) = flow.finish(&path).unwrap().save().unwrap();
        assert_eq!(
            secret(&config(id, source.clone()), Some("original")).unwrap(),
            "new"
        );
        remove(id, &source).unwrap();
        let sent = server.join().unwrap();
        assert!(sent[0].contains("code_verifier=") && sent[1].contains("refresh_token=first"));
        if id == "gitlab-duo" {
            assert!(sent[2].contains("token=new"));
        }
    }
}

#[test]
fn claude_organization_keys_pin_one_workspace_for_lists_and_turns() {
    let local = Local::new();
    let id = "anthropic";
    let key = "fixture-anthropic-key";
    let admin = "sk-ant-admin-test";
    assert!(
        save_key_with_fields(id, admin, &["wrkspc_A".into()])
            .is_err_and(|e| e.contains("developer"))
    );
    let provider = PiProvider::find(id).unwrap();
    cloud::ENV.with(|e| {
        e.borrow_mut()
            .insert("ANTHROPIC_API_KEY".into(), admin.into())
    });
    assert!(
        catalog_connection(
            provider,
            &AuthSource::Environment,
            None,
            &LoginPin::default()
        )
        .is_err()
    );
    update_store(&storage_path(), |data| {
        data["keys"][id] = json!(admin);
        Ok(())
    })
    .unwrap();
    assert!(
        catalog_connection(provider, &AuthSource::SavedKey, None, &LoginPin::default()).is_err()
    );
    remove(id, &AuthSource::SavedKey).unwrap();
    let route = "ANTHROPIC_WORKSPACE_ID";
    let set = |workspace: &str| {
        cloud::ENV.with(|e| {
            e.borrow_mut().extend([
                ("ANTHROPIC_API_KEY".into(), "env-anthropic-key".into()),
                (route.into(), workspace.into()),
            ]);
        })
    };
    let models = |cfg: &DirectModelProviderConfig| {
        provider_models(cfg.kind, &cfg.auth_source, None, Duration::from_secs(2))
    };
    set("wrkspc_01Env");
    save_key(id, key).unwrap();
    let mut cfg = config(id, AuthSource::SavedKey);
    cfg.stream = true;
    let check = |cfg: &DirectModelProviderConfig, key: &str, expected: Option<&str>| {
        let header = "anthropic-workspace-id:";
        let server = local.serve_bytes(vec![
            (
                200,
                json!({"data":[{"id":cfg.model,"type":"model"}]})
                    .to_string()
                    .into_bytes(),
            ),
            (200, reply(ModelApi::Messages, true)),
        ]);
        assert_eq!(models(cfg).unwrap().len(), 1);
        assert_eq!(first_step(cfg.clone()).unwrap().step.tool_calls.len(), 1);
        let sent = server.join().unwrap();
        assert_eq!(sent.len(), 2);
        for req in sent {
            assert!(req.contains(&format!("x-api-key: {key}")));
            assert_eq!(
                req.lines()
                    .find_map(|line| line.strip_prefix(header).map(str::trim)),
                expected
            );
        }
    };
    check(&cfg, key, None);
    save_key_with_fields(id, key, &["wrkspc_01Saved".into()]).unwrap();
    for invalid in [
        "default",
        "not-a-workspace",
        "wrkspc_",
        "wrkspc_other/space",
        "wrkspc_X\r\nAuthorization:test",
    ] {
        assert!(save_key_with_fields(id, "replacement", &[invalid.into()]).is_err());
    }
    assert!(
        billing_target(id, &cfg.auth_source)
            .unwrap()
            .contains("wrkspc_01Saved")
    );
    check(&cfg, key, Some("wrkspc_01Saved"));
    let named = AuthSource::parse("saved-key:studio").unwrap();
    let home = AuthSource::KeyProfile("home".into());
    let mut studio = cfg.clone();
    studio.auth_source = named.clone();
    let workspace = "wrkspc_01Studio";
    save_private_key(id, &named, "studio-key", &[workspace.into()]).unwrap();
    save_private_key(id, &home, "home-key", &[]).unwrap();
    assert!(billing_target(id, &named).unwrap().contains(workspace));
    assert!(
        saved_sources()
            .unwrap()
            .iter()
            .any(|(p, s, _)| p == id && s == &named)
    );
    assert!(
        save_private_key(id, &AuthSource::KeyProfile("../unsafe".into()), "oops", &[]).is_err()
    );
    assert!(save_private_key(id, &named, admin, &[]).is_err());
    check(&studio, "studio-key", Some(workspace));
    let server = local.serve(vec![(401, json!({"error":{"message":"studio-key"}}))]);
    assert!(first_step(studio.clone()).is_err());
    let sent = server.join().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].contains("studio-key") && !sent[0].contains("home-key") && !sent[0].contains(key)
    );
    assert!(present(id, &named));
    remove(id, &named).unwrap();
    assert!(!present(id, &named));
    assert!(models(&studio).is_err() && first_step(studio).is_err());
    let mut personal = cfg.clone();
    personal.auth_source = home;
    check(&personal, "home-key", None);
    let mut env = config(id, AuthSource::Environment);
    env.stream = true;
    check(&env, "env-anthropic-key", Some("wrkspc_01Env"));
    set("unsafe-id");
    assert!(check_destination(env.kind, &env.auth_source, &env.model).is_err());
    assert!(models(&env).unwrap_err().contains(route));
    assert!(first_step(env).is_err());
    check(&cfg, key, Some("wrkspc_01Saved"));
    save_key(id, key).unwrap();
    check(&cfg, key, None);
}

#[test]
fn claude_federation_refreshes_without_leaking_projected_tokens_or_falling_back() {
    let local = Local::new();
    let jwt = local.root.join("oidc.jwt");
    fs::write(&jwt, "aaa.bbb.ccc\n").unwrap();
    cloud::ENV.with(|e| {
        e.borrow_mut().extend([
            (
                "ANTHROPIC_IDENTITY_TOKEN_FILE".into(),
                jwt.to_string_lossy().to_string(),
            ),
            (
                "ANTHROPIC_ORGANIZATION_ID".into(),
                "12345678-9abc-4def-8123-456789abcdef".into(),
            ),
            ("ANTHROPIC_FEDERATION_RULE_ID".into(), "fdrl_test".into()),
            ("ANTHROPIC_WORKSPACE_ID".into(), "wrkspc_test".into()),
        ])
    });
    save_key("anthropic", "unrelated-secret").unwrap();
    let mut cfg = config("anthropic", AuthSource::Cloud);
    cfg.stream = true;
    let issued = |id: &str| {
        json!({"access_token":format!("sk-ant-oat01-{id}"),"expires_in":300,
        "token_type":"Bearer","scope":match id{"rotated"=>"workspace:developer","admin"=>"org:admin",_=>"workspace:inference"}})
        .to_string()
        .into_bytes()
    };
    let server = local.serve_bytes(vec![
        (200, issued("old")),
        (401, b"{}".to_vec()),
        (200, issued("new")),
        (200, reply(ModelApi::Messages, true)),
    ]);
    let step = first_step(cfg.clone()).unwrap();
    assert_eq!(step.step.tool_calls.len(), 1);
    assert_eq!(step.known_token_delta, 15);
    let reqs = server.join().unwrap();
    assert!(
        reqs[0].contains("aaa.bbb.ccc")
            && reqs[2].contains("fdrl_test")
            && reqs[2].contains("wrkspc_test")
    );
    assert!(
        reqs[1].contains("Bearer sk-ant-oat01-old")
            && reqs[3].contains("Bearer sk-ant-oat01-new")
            && reqs.iter().all(|r| !r.contains("anthropic-workspace-id:"))
    );
    assert!(
        !reqs[3].contains("aaa.bbb.ccc")
            && !reqs[3].to_lowercase().contains("x-api-key")
            && !reqs[3].contains("unrelated-secret")
    );
    fs::write(&jwt, "ddd.eee.fff").unwrap();
    let server = local.serve_bytes(vec![(200, issued("rotated"))]);
    assert_eq!(secret(&cfg, None).unwrap(), "sk-ant-oat01-rotated");
    assert!(server.join().unwrap()[0].contains("ddd.eee.fff"));
    fs::write(&jwt, "ggg.hhh.iii").unwrap();
    let server = local.serve_bytes(vec![(200, issued("admin"))]);
    assert!(
        secret(&cfg, None)
            .unwrap_err()
            .message
            .contains("workspace:inference")
    );
    assert_eq!(server.join().unwrap().len(), 1);
    let mut profile = json!({"organization_id":"org-demo","workspace_id":"wrkspc_dev",
        "authentication":{"type":"oidc_federation","federation_rule_id":"fdrl_dev"}});
    let body = anthropic::federation(Some(&profile)).unwrap();
    assert_eq!(body["assertion"], "ggg.hhh.iii");
    assert_eq!(body["federation_rule_id"], "fdrl_dev");
    assert_eq!(body["workspace_id"], "wrkspc_dev");
    profile["workspace_id"] = json!("default");
    assert_eq!(
        anthropic::federation(Some(&profile)).unwrap()["workspace_id"],
        "default"
    );
    profile["workspace_id"] = json!("another-workspace");
    assert!(anthropic::federation(Some(&profile)).is_err());
    profile["workspace_id"] = json!("wrkspc_dev");
    profile["authentication"]["identity_token"] = json!({"source":"unknown"});
    assert!(anthropic::federation(Some(&profile)).is_err());
    fs::write(&jwt, "malformed").unwrap();
    assert!(secret(&cfg, None).is_err());
    assert!(save_key("anthropic", "sk-ant-oat01-non-api").is_err());
}
#[test]
fn claude_console_browser_helper_only_handles_authentication_and_native_calls_refresh() {
    let local = Local::new();
    let bin = local
        .root
        .join(if cfg!(windows) { "ant.exe" } else { "ant" });
    fs::write(local.root.join("oppi-fixture-only"), "").unwrap();
    fs::write(local.root.join("active_config"), "existing-workspace").unwrap();
    cloud::ENV.with(|e| {
        e.borrow_mut().extend([
            (
                "ANTHROPIC_CONFIG_DIR".into(),
                local.root.to_string_lossy().to_string(),
            ),
            ("ANTHROPIC_API_KEY".into(), "another-billing-method".into()),
            ("OPPI_ANTHROPIC_CLI".into(), "./ant".into()),
        ])
    });
    assert!(anthropic::prepare("studio", false, Some(ClaudeLogin::Browser(&|| false))).is_err());
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ant.rs");
    assert!(
        Command::new("rustc")
            .arg("--edition=2024")
            .arg(fixture)
            .arg("-o")
            .arg(&bin)
            .status()
            .unwrap()
            .success()
    );
    cloud::ENV.with(|e| {
        e.borrow_mut().insert(
            "OPPI_ANTHROPIC_CLI".into(),
            bin.to_string_lossy().to_string(),
        )
    });
    assert!(anthropic::prepare("studio", false, Some(ClaudeLogin::Browser(&|| true))).is_err());
    assert!(!local.root.join("configs").exists());
    let grant = anthropic::prepare("studio", false, Some(ClaudeLogin::Browser(&|| false))).unwrap();
    assert!(saved_sources().unwrap().is_empty());
    let (_, source) = grant.save().unwrap();
    let mut cfg = config("anthropic", source.clone());
    cfg.stream = true;
    let server = local.serve_bytes(vec![
        (401, b"{}".to_vec()),
        (200, reply(ModelApi::Messages, true)),
    ]);
    assert_eq!(first_step(cfg.clone()).unwrap().step.tool_calls.len(), 1);
    let requests = server.join().unwrap();
    assert!(requests[0].contains("Bearer sk-ant-oat01-initial"));
    assert!(requests[1].contains("Bearer sk-ant-oat01-rotated"));
    assert!(
        requests
            .iter()
            .all(|r| r.contains("/api.anthropic.com/v1/messages")
                && !r.contains("owner-refresh")
                && !r.contains("another-billing"))
    );
    assert_eq!(
        fs::read_to_string(local.root.join("active_config")).unwrap(),
        "existing-workspace"
    );
    assert_eq!(anthropic::profiles(), ["studio"]);
    let file = local.root.join("oppi/credentials/studio.json");
    // A second browser approval under the same name can overwrite ant's credential.
    let before = fs::read(&file).unwrap();
    assert!(
        anthropic::prepare("studio", false, Some(ClaudeLogin::Browser(&|| false)))
            .err()
            .unwrap()
            .contains("Choose a new Claude Console profile name")
    );
    assert_eq!(fs::read(&file).unwrap(), before);
    fs::write(
        &file,
        r#"{"type":"oauth_token","scope":"user:inference user:profile user:developer","organization_uuid":"org1","workspace_id":"wrkspc_1","access_token":"sk-ant-oat01-expired","refresh_token":"owner-refresh","expires_at":1}"#,
    )
    .unwrap();
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|workers| {
        for _ in 0..4 {
            let path = storage_path();
            let env = cloud::ENV.with(|e| e.borrow().clone());
            let (start, cfg) = (&start, &cfg);
            workers.spawn(move || {
                TEST_PATH.with(|p| p.replace(Some(path)));
                cloud::ENV.with(|e| e.replace(env));
                start.wait();
                assert_eq!(secret(cfg, None).unwrap(), "sk-ant-oat01-rotated");
            });
        }
    });
    // One 401 above, then one expiry shared across the four workers.
    assert_eq!(
        fs::read(local.root.join("oppi/refresh-count")).unwrap(),
        b"11"
    );
    assert!(
        !read_store(&storage_path())
            .unwrap()
            .to_string()
            .contains("owner-refresh")
    );
    remove("anthropic", &source).unwrap();
    assert!(file.is_file());
    fs::write(
        local.root.join("oppi/configs/studio.json"),
        r#"{"authentication":{"type":"user_oauth"},"scope":"org:admin"}"#,
    )
    .unwrap();
    assert!(anthropic::prepare("studio", false, None).is_err());

    let (send, input) = mpsc::channel();
    drop(send);
    let cancel = ClaudeLogin::Code {
        show: &|_, _| Ok(()),
        input: &input,
    };
    let err = anthropic::prepare("travel", false, Some(cancel))
        .err()
        .unwrap();
    assert!(err.contains("cancelled"));
    assert!(!local.root.join("oppi/credentials/travel.json").exists());
    let (send, input) = mpsc::channel();
    let attempts = std::cell::Cell::new(0);
    let show = |url: &str, retry: bool| {
        assert!(url.starts_with("https://platform.claude.com/oauth/authorize?"));
        assert!(!url.contains("NEVER-SEEN"));
        assert_eq!(retry, attempts.get() > 0);
        let value = match attempts.get() {
            0 => "wrong-code#wrong-state",
            1 => "sk-ant-api03-NEVER-SEEN",
            2 => "fixture-code-NEVER-SEEN#sssssssssssssssssssssssssssssssssssssssssss",
            _ => panic!("code was rejected"),
        };
        attempts.set(attempts.get() + 1);
        send.send(value.to_string()).unwrap();
        Ok(())
    };
    let login = ClaudeLogin::Code {
        show: &show,
        input: &input,
    };
    let grant = anthropic::prepare("travel", false, Some(login)).unwrap();
    assert_eq!(attempts.get(), 3);
    let (_, source) = grant.save().unwrap();
    assert_eq!(
        secret(&config("anthropic", source), None).unwrap(),
        "sk-ant-oat01-initial"
    );
    assert_eq!(
        fs::read_to_string(local.root.join("active_config")).unwrap(),
        "existing-workspace"
    );
}

#[test]
fn claude_developer_links_pin_billing_reread_rotated_tokens_and_preserve_owner_files() {
    let local = Local::new();
    cloud::ENV.with(|e| {
        e.borrow_mut().insert(
            "ANTHROPIC_CONFIG_DIR".into(),
            local.root.to_string_lossy().to_string(),
        )
    });
    for name in ["configs", "credentials"] {
        fs::create_dir(local.root.join(name)).unwrap();
    }
    let path = local.root.join("configs/dev.json");
    let creds = local.root.join("credentials/dev.json");
    let mut profile = json!({"version":"1.0","authentication":{"type":"user_oauth"},"workspace_id":"wrkspc_project"});
    fs::write(&path, profile.to_string()).unwrap();
    let write = |id: &str, expires: Value| {
        fs::write(
            &creds,
            json!({"access_token":format!("sk-ant-oat01-{id}"),
        "refresh_token":"owner-secret","expires_at":expires})
            .to_string(),
        )
        .unwrap()
    };
    write("expired", json!(now_millis_i64() / 1000 - 1));
    assert!(anthropic::link("dev", false).is_err());
    write("a", json!(now_millis_i64() / 1000 + 1200));
    assert_eq!(anthropic::profiles(), ["dev"]);
    let src = anthropic::link("dev", false).unwrap();
    let cfg = config("anthropic", src.clone());
    let server=local.serve_bytes(vec![
        (200,json!({"data":[{"id":"claude-opus-5-6","display_name":"Opus"},
            {"id":"claude-haiku-5-5","display_name":"Haiku","max_input_tokens":118000},
            {"id":"claude-haiku-5-5"},{"id":"untrusted-provider","base_url":"https://other.invalid"}]}).to_string().into_bytes()),
        (200,reply(ModelApi::Messages,true)),
    ]);
    let models = provider_models(cfg.kind, &src, None, Duration::from_secs(2)).unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].context_window, Some(118000));
    let first_step = first_step(DirectModelProviderConfig {
        stream: true,
        ..cfg.clone()
    })
    .unwrap();
    assert_eq!(first_step.known_token_delta, 15);
    assert_eq!(first_step.step.tool_calls.len(), 1);
    let sent = server.join().unwrap();
    assert!(sent[0].starts_with("GET /api.anthropic.com/v1/models?limit=1000"));
    assert!(sent[1].starts_with("POST /api.anthropic.com/v1/messages"));
    assert!(sent.iter().all(|req| req.contains("Bearer sk-ant-oat01-a")
        && !req.contains("x-api-key")
        && !req.contains("owner-secret")));
    assert!(
        anthropic::prepare("dev", false, Some(ClaudeLogin::Browser(&|| false)))
            .err()
            .unwrap()
            .contains("existing SDK profile")
    );
    let first = secret(&cfg, None).unwrap();
    assert_eq!(first, "sk-ant-oat01-a");
    assert!(secret(&cfg, Some(&first)).is_err());
    write("b", json!(now_millis_i64() / 1000 + 3600));
    assert_eq!(secret(&cfg, Some(&first)).unwrap(), "sk-ant-oat01-b");
    let contents = read_store(&storage_path()).unwrap().to_string();
    assert!(!contents.contains("sk-ant") && !contents.contains("owner-secret"));
    assert_eq!(
        billing_target("anthropic", &src).as_deref(),
        Some("Console · wrkspc_project")
    );
    let other = local.root.join("different-sdk");
    for folder in ["configs", "credentials"] {
        fs::create_dir_all(other.join(folder)).unwrap();
        let name = format!("{folder}/dev.json");
        fs::copy(local.root.join(&name), other.join(&name)).unwrap();
    }
    let switch = |path: &Path| {
        cloud::ENV.with(|e| {
            e.borrow_mut().insert(
                "ANTHROPIC_CONFIG_DIR".into(),
                path.to_string_lossy().to_string(),
            )
        })
    };
    switch(&other);
    assert!(check_destination(cfg.kind, &src, &cfg.model).is_err());
    assert!(secret(&cfg, None).is_err());
    assert!(anthropic::link("dev", false).is_err());
    switch(&local.root);
    for (field, val) in [
        ("client_id", "another-client"),
        ("scope", "workspace:developer"),
    ] {
        profile[field] = json!(val);
        fs::write(&path, profile.to_string()).unwrap();
        assert!(secret(&cfg, None).is_err());
        assert!(anthropic::link("dev", false).is_err());
        profile[field] = Value::Null;
    }
    fs::write(&path, profile.to_string()).unwrap();
    assert_eq!(secret(&cfg, None).unwrap(), "sk-ant-oat01-b");
    let original = fs::read(&creds).unwrap();
    for (field, val) in [
        ("workspace_id", "wrkspc_wrong"),
        ("scope", "org:admin"),
        ("scope", "user:inference user:sessions:claude_code"),
        ("type", "untrusted"),
    ] {
        let mut wrong: Value = serde_json::from_slice(&original).unwrap();
        wrong[field] = json!(val);
        fs::write(&creds, wrong.to_string()).unwrap();
        assert!(secret(&cfg, None).is_err());
        assert!(anthropic::link("dev", true).is_err());
    }
    fs::write(&creds, original).unwrap();
    profile["authentication"]["console_url"] = json!("https://example.invalid");
    fs::write(&path, profile.to_string()).unwrap();
    assert!(anthropic::link("dev", true).is_err());
    profile["authentication"]["console_url"] = Value::Null;
    profile["organization_id"] = json!("org2");
    fs::write(&path, profile.to_string()).unwrap();
    assert!(check_destination(cfg.kind, &src, &cfg.model).is_err());
    assert!(secret(&cfg, None).is_err());
    assert!(anthropic::link("dev", false).is_err());
    profile["workspace_id"] = json!("wrkspc_billing");
    fs::write(&path, profile.to_string()).unwrap();
    let review = anthropic::ClaudeRelink::review("dev").unwrap();
    assert!(review.detail().contains("wrkspc_project"));
    assert!(review.detail().contains("wrkspc_billing"));
    let pending = review.clone().confirm().unwrap();
    profile["workspace_id"] = json!("wrkspc_changed");
    fs::write(&path, profile.to_string()).unwrap();
    assert!(review.confirm().is_err());
    assert!(pending.save().is_err());
    let approved = anthropic::ClaudeRelink::review("dev").unwrap();
    let outdated = approved.clone();
    approved.confirm().unwrap().save().unwrap();
    assert!(outdated.confirm().is_err());
    assert_eq!(
        billing_target("anthropic", &src).as_deref(),
        Some("Console · wrkspc_changed")
    );
    remove("anthropic", &src).unwrap();
    assert!(secret(&cfg, None).is_err());
    assert!(fs::read_to_string(creds).unwrap().contains("owner-secret"));
    profile["base_url"] = json!("https://example.invalid");
    fs::write(&path, profile.to_string()).unwrap();
    assert!(anthropic::link("dev", true).is_err());
}

#[test]
fn model_pagination_stays_on_the_original_connection_and_rejects_repeated_cursors() {
    let local = Local::new();
    let src = AuthSource::SavedKey;
    let secret = "private-page-key";
    for id in ["anthropic", "google", "fireworks"] {
        let kind = if id == "google" {
            DirectModelProviderKind::Google
        } else {
            DirectModelProviderKind::Catalog(PiProvider::find(id).unwrap())
        };
        let row = match kind {
            DirectModelProviderKind::Google => {
                json!({"name":format!("models/{}",GEMINI_MODEL_CATALOG[0])})
            }
            DirectModelProviderKind::Catalog(p) => {
                json!({"id":p.spec().initial,"name":p.spec().initial})
            }
            _ => unreachable!(),
        };
        let part = |cursor: &str| {
            if id == "anthropic" {
                json!({"data":[],"has_more":true,"last_id":cursor})
            } else {
                json!({"models":[],"nextPageToken":cursor})
            }
        };
        let call = || provider_models(kind, &src, None, Duration::from_secs(3));
        save_key(id, secret).unwrap();
        let server = local.serve(vec![
            (200, part("opaque&scope=other")),
            (200, json!({"data":[row,row]})),
            (200, part("repeat")),
            (200, part("repeat")),
            (200, part(secret)),
            (200, part("expired")),
            (403, json!({"secret":secret})),
        ]);
        assert_eq!(call().unwrap().len(), 1);
        for _ in 0..3 {
            let error = call().unwrap_err();
            assert!(!error.contains(secret));
        }
        let requests = server.join().unwrap();
        let path = |i: usize| requests[i].split_whitespace().nth(1).unwrap();
        let name = if id == "anthropic" {
            "after_id"
        } else {
            "pageToken"
        };
        assert_eq!(
            path(1),
            format!("{}&{name}=opaque%26scope%3Dother", path(0))
        );
        assert!(
            requests
                .iter()
                .all(|r| r.contains(secret) && !r.lines().next().unwrap().contains(secret))
        );
    }
}

#[test]
fn refresh_checks_each_provider_and_rejects_untrusted_billing_or_capabilities() {
    let local = Local::new();
    let timeout = Duration::from_secs(2);
    let src = AuthSource::SavedKey;
    let mut count = 0;
    for kind in PiProvider::all()
        .map(DirectModelProviderKind::Catalog)
        .chain([DirectModelProviderKind::Google])
        .filter(|kind| supports_model_list(*kind))
    {
        let id = kind.id();
        let key = format!("fixture-private-{id}");
        let src = if id == "anthropic-google" {
            assert!(save_key(id, &key).is_err());
            cloud::ENV.with(|e| {
                e.borrow_mut()
                    .insert(token_env(id).unwrap().to_string(), key.clone())
            });
            AuthSource::Token
        } else {
            save_key(id, &key).unwrap();
            src.clone()
        };
        let model = match kind {
            _ if id == "fireworks-nexus" => "accounts/fireworks/models/loaded",
            DirectModelProviderKind::Catalog(p) if p.spec().discovery => "loaded:latest",
            DirectModelProviderKind::Catalog(p) => &p.spec().initial,
            _ => GEMINI_MODEL_CATALOG[0],
        };
        let name = if id == "fireworks" {
            model.to_string()
        } else {
            format!("models/{model}")
        };
        let row = json!({"id":model, "name":name,"display_name": format!("model {key}"),
            "limit":{"context":65536}, "baseUrl":"https://other.invalid", "api":"other", "price":0});
        let data = json!({"result":{"models":[
            {"id":model,"name":format!("models/{model}"),"capabilities":{"tools":false}},
            {"id":model,"name":format!("models/{model}"),"supportedGenerationMethods":["embedContent"]},
            {"id":model,"name":format!("models/{model}"),"supported_parameters":["temperature"]},
            {"id":"untrusted id","name":"models/bad"}, {"id":format!("echo-{key}")},row,row]}});
        let data = if id == "cline-pass" {
            json!({"clinePass":[{"id":"cline-free/example"},{"id":format!("cline-pass/{model}"),"context_length":65536}],"free":[{"id":"api/paid"}]})
        } else {
            data
        };
        let server = local.serve(vec![(200, data), (401, json!({"message":key}))]);
        let models =
            provider_models(kind, &src, None, timeout).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(models.len(), 1, "{id}");
        assert_eq!(models[0].display_name, model);
        assert_eq!(models[0].context_window, Some(65536));
        let error = provider_models(kind, &src, None, timeout).unwrap_err();
        assert!(error.contains("401") && !error.contains(&key));
        let sent = server.join().unwrap();
        for r in sent {
            let req = r.to_ascii_lowercase();
            assert!(
                req.starts_with("get /")
                    && (req.contains("/models")
                        || id == "radius" && req.starts_with("get /radius.pi.dev/v1/config ")
                        || id == "cline-pass"
                            && req.starts_with(
                                "get /api.cline.bot/api/v1/ai/cline/recommended-models "
                            ))
                    && !req.contains("other.invalid"),
                "{id}"
            );
            assert!(req.contains("user-agent: oppi/"));
            let header = match id {
                "azure" => "api-key",
                "anthropic" => "x-api-key",
                "google" => "x-goog-api-key",
                "vercel-ai-gateway" | "cline-pass" => {
                    assert!(!req.contains(&key));
                    continue;
                }
                _ => "authorization",
            };
            assert!(
                req.contains(&format!("\n{header}: ")) && req.contains(&key),
                "{id}"
            );
            assert_eq!(
                req.contains("\nauthorization: "),
                header == "authorization",
                "{id}"
            );
            match id {
                "anthropic" => assert!(req.contains("anthropic-version: 2023-06-01")),
                "fireworks" => assert!(req.starts_with("get /api.fireworks.ai/v1/accounts/fireworks/models?filter=supports_serverless%3dtrue")),
                "zenmux" => assert!(req.starts_with("get /zenmux.ai/api/v1/models ")),
                id if id.starts_with("stepfun") => {
                    let base = kind.catalog_model(model).unwrap().base.trim_start_matches("https://");
                    assert!(req.starts_with(&format!("get /{base}/models ")), "{id}");
                }
                "opencode" => assert!(req.starts_with("get /opencode.ai/inference/v1/models ")),
                "opencode-go" => {
                    assert!(req.starts_with("get /opencode.ai/inference/go/v1/models "))
                }
                "openrouter" => assert!(req.starts_with("get /openrouter.ai/api/v1/models/user ")),
                "google" => assert!(req.starts_with(
                    "get /generativelanguage.googleapis.com/v1beta/models?pagesize=1000 "
                )),
                "anthropic-google" => {
                    assert!(req.starts_with("get /claude.googleapis.com/v1/projects/project-one/locations/global/workspaces/wrkspc_01gcp/invoke/v1/models?limit=1000 "));
                    assert!(!req.contains("x-api-key:") && !req.contains("anthropic-workspace-id:"));
                }
                "anthropic-aws" => {
                    assert!(req.starts_with("get /aws-external-anthropic.us-west-2.api.aws/v1/models?limit=1000 "));
                    assert!(req.contains("anthropic-workspace-id: wrkspc_01aws"));
                }
                "bedrock-mantle" => {
                    assert!(req.starts_with("get /bedrock-mantle.us-west-2.api.aws/v1/models "))
                }
                "coreweave" => assert!(req.contains("openai-project: oppi-team/coding")),
                _ => {}
            }
        }
        count += 1;
    }
    assert!(count >= 90, "{count} model list routes");
    let google = DirectModelProviderKind::Google;
    assert!(provider_models(google, &src, Some("GOOGLE_API_KEY"), timeout).is_err());
    assert!(
        provider_models(
            google,
            &AuthSource::Environment,
            Some("UNRELATED_KEY"),
            timeout
        )
        .is_err()
    );
    let xai = DirectModelProviderKind::Catalog(PiProvider::find("xai").unwrap());
    let protected = PiProvider::find("xai")
        .unwrap()
        .models()
        .find(|(_, m)| m.requires_account)
        .unwrap()
        .0;
    let server = local.serve(vec![
        (200, json!({"data":[{"id":protected}]})),
        (302, json!({})),
        (200, json!({"data":{}})),
    ]);
    for _ in 0..3 {
        assert!(provider_models(xai, &src, None, timeout).is_err());
    }
    server.join().unwrap();
}

#[test]
fn nexus_uses_the_api_wire_id_and_radius_only_lists_its_chat_models() {
    let local = Local::new();
    let nexus = "fireworks-nexus";
    let lane = "accounts/fireworks/routers/fast-model";
    let data = json!({"data":[
        {"id":"auto","display_name":"Nexus Auto"},
        {"id":"internal","usage_identifier":lane,"display_name":"Fast","context_length":92000},
        {"id":"spot","serverless_mode":"flex-spot"},
        {"id":"accounts/other/models/unknown"},
        {"id":"accounts/fireworks/routers/other?route=private"},
        {"id":"costly","service_tier":"priority"},
        {"id":"image","output_modalities":["image"]},
        {"id":"no-tools","supports_tools":false}
    ]});
    save_key(nexus, "fw_nexus_fixture").unwrap();
    let mut cfg = config(nexus, AuthSource::SavedKey);
    let server = local.serve_bytes(vec![
        (200, data.to_string().into_bytes()),
        (200, reply(ModelApi::Chat, true)),
    ]);
    let models = provider_models(cfg.kind, &cfg.auth_source, None, Duration::from_secs(2)).unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "auto");
    assert_eq!(models[1].id, lane);
    assert_eq!(models[1].context_window, Some(92000));
    let spec = cfg.kind.catalog_model(lane).unwrap();
    assert_eq!(spec.context, 0);
    assert_eq!(spec.levels, ["off"]);
    assert_eq!(cfg.auth_source.plan(nexus), None);
    cfg.model = models[1].id.clone();
    cfg.stream = true;
    assert_eq!(first_step(cfg).unwrap().step.tool_calls.len(), 1);
    let sent = server.join().unwrap();
    assert!(sent[0].starts_with("GET /api.fireworks.ai/v1/serverless/models "));
    assert!(
        sent[1].starts_with("POST /api.fireworks.ai/inference/v1/chat/completions ")
            && sent[1].contains(lane)
    );
    let cfg = config("radius", AuthSource::SavedKey);
    save_key("radius", "radius-fixture").unwrap();
    let data = json!({"baseUrl":"https://other.invalid","defaultModel":"another",
        "models":[{"id":cfg.model,"name":"Radius fixture","contextWindow":12345}],
        "decision":[{"id":"other"}],"images":[{"id":"another"}]});
    let server = local.serve(vec![(200, data)]);
    let models = provider_models(cfg.kind, &cfg.auth_source, None, Duration::from_secs(2)).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].display_name, "Radius fixture");
    assert_eq!(models[0].context_window, Some(12345));
    let sent = server.join().unwrap();
    assert!(
        sent[0].starts_with("GET /radius.pi.dev/v1/config ")
            && sent[0].contains("Bearer radius-fixture")
    );
}

#[test]
fn discovery_uses_the_selected_connection_and_never_adopts_an_advertised_origin() {
    let local = Local::new();
    let timeout = Duration::from_secs(2);
    for p in PiProvider::all().filter(|p| p.spec().discovery) {
        let key = format!("fixture-{}", p.id());
        save_key(p.id(), &key).unwrap();
        let id = if p.id() == "fireworks-nexus" {
            "accounts/fireworks/models/example"
        } else {
            "my/model:1"
        };
        let data = json!({"data":[{"id":id,"context_length":4096,"baseUrl":"https://evil.invalid"},{"id":id},
            {"id":"sk-credential-not-a-model"},{"id":"bad\nid"},{"id":"https://evil.invalid/model"},{"id":"-flag"}]});
        for source in [AuthSource::SavedKey, AuthSource::Local] {
            if source == AuthSource::Local && !p.is_loopback() {
                assert!(validate_source(DirectModelProviderKind::Catalog(p), &source).is_err());
                continue;
            }
            let server = local.serve_bytes(vec![
                (200, data.to_string().into_bytes()),
                (200, reply(ModelApi::Chat, true)),
            ]);
            let rows = provider_models(DirectModelProviderKind::Catalog(p), &source, None, timeout)
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].context_window, Some(4096));
            let mut cfg = config(p.id(), source.clone());
            cfg.model = rows[0].id.clone();
            cfg.stream = true;
            assert_eq!(first_step(cfg).unwrap().known_token_delta, 15);
            let requests = server.join().unwrap();
            assert!(requests[0].starts_with("GET ") && requests[0].contains("/models "));
            assert!(requests[1].contains(id));
            for r in requests {
                assert!(!r.contains("evil.invalid"));
                assert_eq!(r.contains(&key), source == AuthSource::SavedKey);
                assert_eq!(
                    r.to_lowercase().contains("authorization:"),
                    source == AuthSource::SavedKey
                );
            }
        }
        let server = local.serve(vec![(200, json!({"data":[]}))]);
        assert!(
            provider_models(
                DirectModelProviderKind::Catalog(p),
                &AuthSource::SavedKey,
                None,
                timeout
            )
            .is_err()
        );
        server.join().unwrap();
    }
}

#[test]
fn local_keys_are_bound_to_the_same_loopback_address_and_port() {
    let _local = Local::new();
    let p = PiProvider::find("ollama").unwrap();
    let set =
        |s: &str| cloud::ENV.with(|e| e.borrow_mut().insert("OLLAMA_BASE_URL".into(), s.into()));
    set("http://localhost:9060");
    assert_eq!(cloud::local_base(p).unwrap(), "http://127.0.0.1:9060/v1");
    save_key("ollama", "secret-for-local").unwrap();
    let cfg = config("ollama", AuthSource::SavedKey);
    assert_eq!(secret(&cfg, None).unwrap(), "secret-for-local");
    set("http://localhost:9061/v1");
    assert!(check_destination(cfg.kind, &cfg.auth_source, &cfg.model).is_err());
    assert!(secret(&cfg, None).is_err());
    for bad in [
        "https://evil.invalid",
        "http://127.0.0.1.evil.invalid",
        "http://localhost@evil.invalid:9060",
        "http://secret@127.0.0.1:9060",
        "http://localhost:9060?token=test",
        "file:///tmp/x",
        "http://localhost:9060/other",
    ] {
        set(bad);
        assert!(cloud::local_base(p).is_err());
        assert!(!present("ollama", &AuthSource::Local));
    }
}

#[test]
fn saved_regional_keys_never_follow_environment_changes_or_arbitrary_urls() {
    let local = Local::new();
    for (id, fields, needle) in [
        (
            "alibaba-token-plan",
            vec!["cn".to_string()],
            "token-plan.cn-beijing.maas.aliyuncs.com/",
        ),
        (
            "alibaba-coding-plan",
            vec!["cn".into()],
            "coding.dashscope.aliyuncs.com/",
        ),
        ("otari", vec!["eu".into()], "eu.api.otari.ai/"),
        (
            "modal",
            vec!["eu-west".into()],
            "inference.eu-west.modal.direct/v1/",
        ),
        (
            "cloudflare-ai-gateway",
            vec!["account".into(), "prod".into()],
            "cloudflare.com/v1/account/prod/",
        ),
        (
            "cloudflare-workers-ai",
            vec!["account".into()],
            "accounts/account/ai/v1/",
        ),
        ("azure", vec!["example".into()], "example.openai.azure.com/"),
        (
            "anthropic-foundry",
            vec!["https://example.services.ai.azure.com/anthropic/".into()],
            "example.services.ai.azure.com/anthropic/",
        ),
        (
            "snowflake",
            vec!["other-account".into()],
            "other-account.snowflakecomputing.com/",
        ),
        (
            "anthropic-aws",
            vec!["eu-west-1".into(), "wrkspc_03Saved".into()],
            "aws-external-anthropic.eu-west-1.api.aws/v1/messages",
        ),
        (
            "amazon-bedrock",
            vec!["eu-west-1".into()],
            "bedrock-runtime.eu-west-1.amazonaws.com/",
        ),
        (
            "bedrock-mantle",
            vec!["eu-west-1".into()],
            "bedrock-mantle.eu-west-1.api.aws/",
        ),
    ] {
        save_key_with_fields(id, "saved-key-for-region", &fields).unwrap();
        let bad = vec!["http://example.invalid/x".to_string(); fields.len()];
        assert!(save_key_with_fields(id, "untrusted-value", &bad).is_err());
        let mut cfg = config(id, AuthSource::SavedKey);
        cfg.stream = true;
        let api = cfg.kind.catalog_model(&cfg.model).unwrap().api;
        let label = check_destination(cfg.kind, &cfg.auth_source, &cfg.model)
            .unwrap()
            .unwrap();
        assert!(
            label.starts_with("https://")
                && !label.contains("saved-key-for-region")
                && !label.contains('{'),
            "{label}"
        );
        let server = local.serve_bytes(vec![(200, reply(api, true))]);
        first_step(cfg).unwrap();
        let reqs = server.join().unwrap();
        assert!(
            reqs[0].contains(needle) && reqs[0].contains("saved-key-for-region"),
            "{id}"
        );
        if id == "anthropic-aws" {
            assert!(reqs[0].contains("anthropic-workspace-id: wrkspc_03Saved"));
        }
        assert!(!reqs[0].contains("untrusted-value"));
    }
}

#[test]
fn modal_uses_the_selected_gateway_for_model_listing_and_keeps_old_keys_in_the_us() {
    let local = Local::new();
    let p = PiProvider::find("modal").unwrap();
    let set =
        |url: &str| cloud::ENV.with(|e| e.borrow_mut().insert("MODAL_BASE_URL".into(), url.into()));
    set("https://team--app.eu-west.modal.direct/v1/");
    save_key("modal", "wk-fixture.ws-credential").unwrap();
    set("us-west");
    let server = local.serve(vec![(200, json!({"data":[{"id":"my-model"}]}))]);
    provider_models(
        DirectModelProviderKind::Catalog(p),
        &AuthSource::SavedKey,
        None,
        Duration::from_secs(2),
    )
    .unwrap();
    let req = &server.join().unwrap()[0];
    assert!(
        req.starts_with("GET /team--app.eu-west.modal.direct/v1/models ")
            && req.contains("Bearer wk-fixture.ws-credential")
    );
    update_store(&storage_path(), |data| {
        data["keys"]["modal"] = json!("legacy");
        Ok(())
    })
    .unwrap();
    set("eu-west");
    assert_eq!(
        catalog_connection(p, &AuthSource::SavedKey, None, &LoginPin::default())
            .unwrap()
            .1["MODAL_BASE_URL"],
        "us-west"
    );
    for url in [
        "https://evil.invalid",
        "http://inference.eu-west.modal.direct",
        "https://bad@inference.eu-west.modal.direct",
        "https://inference.us-west.modal.direct.invalid",
        "https://inference.us-west.modal.direct/path",
    ] {
        assert!(cloud::modal_base(Some(url.into())).is_err());
    }
}

#[test]
fn plan_mismatches_stop_before_storage_or_network() {
    let _local = Local::new();
    for (id, key) in [
        ("firepass", "fw_fixture"),
        ("fireworks", "fpk_fixture"),
        ("fireworks-nexus", "fpk_fixture"),
        ("xiaomi", "tp-fixture"),
        ("xiaomi", "ttp-fixture"),
        ("xiaomi-token-plan-ams", "sk-fixture"),
    ] {
        assert!(save_key(id, key).is_err());
        let provider = PiProvider::find(id).unwrap();
        cloud::ENV.with(|e| {
            e.borrow_mut()
                .insert(provider.spec().env.clone(), key.into())
        });
        assert!(
            catalog_connection(
                provider,
                &AuthSource::Environment,
                None,
                &LoginPin::default()
            )
            .is_err()
        );
    }
    assert!(saved_sources().unwrap().is_empty());
    assert!(save_key("xiaomi-token-plan-sgp", "tp-example").is_ok());
    assert!(save_key("xiaomi", "sk-example").is_ok());
    assert!(save_key("firepass", "fpk_example").is_ok());
}

#[test]
fn restored_turns_accept_token_rotation_but_stop_on_profile_replacement() {
    let local = Local::new();
    let id = "kimi-coding";
    let cfg = config(id, AuthSource::Account("studio".into()));
    let pin = LoginPin::default();
    update_store(&storage_path(), |data| {
        data["accounts"][id]["studio"] = json!({"access":"legacy-access","refresh":"renew-me",
            "clientId":"oppi","expires":i64::MAX});
        Ok(())
    })
    .unwrap();
    let access = |login: &LoginPin, rejected| secret_at(&cfg, &Value::Null, rejected, login);
    assert_eq!(access(&pin, None).unwrap(), "legacy-access");
    let snapshot = ProviderTranscriptReplaySnapshot {
        turn_id: "turn-a".into(),
        model_provider: cfg.clone(),
        login_binding: pin.snapshot("turn-a"),
        completed_model_steps: None,
        messages: vec![],
        remaining_tool_calls: vec![],
    };
    let wire = serde_json::to_string(&snapshot).unwrap();
    let data = read_store(&storage_path()).unwrap();
    assert!(!wire.contains(data["loginReplayKey"].as_str().unwrap()));
    assert!(!wire.contains("legacy-access") && !wire.contains("renew-me"));
    let server = local.serve(vec![(
        200,
        json!({"access_token":"rotated","refresh_token":"new","expires_in":600}),
    )]);
    assert_eq!(
        access(&LoginPin::default(), Some("legacy-access")).unwrap(),
        "rotated"
    );
    server.join().unwrap();
    let restored =
        DirectProviderResumeState::from_replay_snapshot(&serde_json::from_str(&wire).unwrap());
    assert_eq!(
        access(&restored.login, Some("legacy-access")).unwrap(),
        "rotated"
    );
    let mut other = snapshot.clone();
    other.turn_id = "turn-b".into();
    assert!(access(&LoginPin::restore(&other), None).is_err());
    other.login_binding = Some(String::new());
    assert!(access(&LoginPin::restore(&other), None).is_err());
    let mut replacement = initial(id, "studio").unwrap();
    replacement.credentials = json!({"access":"replacement","expires":i64::MAX});
    replacement.save().unwrap();
    for login in [pin, restored.login, LoginPin::restore(&snapshot)] {
        assert!(
            access(&login, None)
                .unwrap_err()
                .message
                .contains("changed")
        );
    }
    assert_eq!(access(&LoginPin::default(), None).unwrap(), "replacement");
}

#[test]
fn rejected_requests_never_follow_a_new_login_in_the_same_profile() {
    let local = Local::new();
    for id in ["kimi-coding", "openai", "google", "github-copilot"] {
        let sign_in = move |key: &str| {
            let mut grant = initial(id, "work").unwrap();
            grant.credentials = json!({"access":key,"clientId":"oppi","expires":i64::MAX,
                "binding":cloud::binding(id).unwrap()});
            grant.save().unwrap().1
        };
        let source = sign_in("ghu_original");
        let mut cfg = if let Some(p) = PiProvider::find(id) {
            config(p.id(), source)
        } else {
            let model = if id == "google" {
                "gemini-2.5-flash"
            } else {
                "gpt-4o"
            };
            serde_json::from_value(json!({"kind":id,"model":model,"authSource":source})).unwrap()
        };
        cfg.stream = true;
        let path = storage_path();
        let env = cloud::ENV.with(|e| e.borrow().clone());
        let server = local.serve_with(vec![(401, b"{}".to_vec())], move |_| {
            TEST_PATH.with(|p| p.replace(Some(path.clone())));
            cloud::ENV.with(|e| e.replace(env.clone()));
            sign_in("ghu_replacement");
        });
        let error = first_step(cfg).unwrap_err();
        assert!(server.join().unwrap()[0].contains("ghu_original"));
        assert!(error.message.contains("changed"), "{id}: {error:?}");
        assert!(!error.message.contains("ghu_"));
    }
}

#[test]
fn concurrent_workers_exchange_one_rotating_token_and_keep_both_profile_updates() {
    let local = Local::new();
    let grant = Grant {
        id: "kimi-coding".into(),
        profile: "shared".into(),
        previous: Value::Null,
        credentials: json!({"access":"old","refresh":"first","clientId":"oppi","expires":0}),
    };
    let (id, source) = grant.save().unwrap();
    let server = local.serve(vec![(
        200,
        json!({"access_token":"new","refresh_token":"second","expires_in":900}),
    )]);
    let start = std::sync::Arc::new(std::sync::Barrier::new(4));
    let threads = (0..4)
        .map(|i| {
            let path = storage_path();
            let fixture = FIXTURE.with(|b| b.borrow().clone());
            let cfg = config(&id, source.clone());
            let start = start.clone();
            std::thread::spawn(move || {
                TEST_PATH.with(|p| p.replace(Some(path)));
                FIXTURE.with(|b| b.replace(fixture));
                start.wait();
                assert_eq!(secret(&cfg, None).unwrap(), "new");
                save_key(
                    ["openai", "google", "anthropic", "openrouter"][i],
                    "fixture",
                )
                .unwrap();
            })
        })
        .collect::<Vec<_>>();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(server.join().unwrap().len(), 1);
    let data = read_store(&storage_path()).unwrap();
    assert_eq!(
        data["accounts"]["kimi-coding"]["shared"]["refresh"],
        "second"
    );
    assert_eq!(data["keys"].as_object().unwrap().len(), 4);
}

#[test]
fn optional_tools_require_selection_network_and_the_same_credential_source() {
    let local = Local::new();
    let runtime = Runtime::new();
    for s in services::ALL {
        let web = s.model.is_none();
        let reply = if s.id == "kagi" {
            json!({"data":{"search":[{"url":"https://example.test/a","title":"fixture","snippet":"hello"}]}})
        } else if web {
            json!({"results":[{"url":"https://example.test/a","title":"fixture","excerpts":["hello"]},{"url":"javascript:test"}]})
        } else {
            json!({"answers":{"check":{"noul":0.95}},"usage":{"input_tokens":8,"output_tokens":2}})
        };
        assert!(s.select(&AuthSource::Environment).is_err());
        let key = format!("fixture-key-{}", s.id);
        cloud::ENV.with(|e| e.borrow_mut().insert(s.env.into(), "different-key".into()));
        save_key(s.id, &key).unwrap();
        assert!(services::active().is_empty());
        s.select(&AuthSource::SavedKey).unwrap();
        let registry = runtime.turn_tool_registry("thread", vec![]);
        let name = format!("{}_{}_saved", s.role(), s.id);
        let definition = registry.get(Some("oppi"), &name).unwrap();
        assert!(definition.requires_approval);
        assert!(definition.capabilities.iter().any(|c| c == "network"));
        let call = ToolCall {
            id: "test".into(),
            namespace: Some("oppi".into()),
            name,
            arguments: if web {
                json!({"query":"public query"})
            } else {
                json!({"question":"Is this positive?","text":"Great!"})
            },
        };
        assert_eq!(
            services::execute(&call, false).status,
            ToolResultStatus::Denied
        );
        let server = local.serve(vec![(200, reply), (401, json!({"message":key}))]);
        let result = services::execute(&call, true);
        assert_eq!(result.status, ToolResultStatus::Ok);
        let out = result.output.unwrap();
        assert!(
            out.contains(if web { "hello" } else { "0.95" })
                && !out.contains("javascript:")
                && !out.contains(&key)
        );
        let error = services::execute(&call, true).error.unwrap();
        assert!(error.contains("401") && !error.contains(&key));
        for req in server.join().unwrap() {
            let (headers, body) = req.split_once("\r\n\r\n").unwrap();
            assert!(
                headers.contains(&key) && !body.contains(&key) && !req.contains("different-key")
            );
            assert!(body.contains(if web {
                "public query"
            } else {
                "Is this positive?"
            }));
        }
        s.select(&AuthSource::Environment).unwrap();
        assert_eq!(
            services::execute(&call, true).status,
            ToolResultStatus::Error
        );
        s.disable().unwrap();
        assert!(services::active().is_empty());
        let named = AuthSource::KeyProfile("studio".into());
        save_private_key(s.id, &named, "named-only", &[]).unwrap();
        s.select(&named).unwrap();
        assert_eq!(services::active()[0].1, named);
        assert!(
            runtime
                .turn_tool_registry("thread", vec![])
                .get(Some("oppi"), &call.name)
                .is_none()
        );
        assert_eq!(
            services::execute(&call, true).status,
            ToolResultStatus::Error
        );
        remove(s.id, &named).unwrap();
        assert!(services::active().is_empty());
        s.select(&AuthSource::SavedKey).unwrap();
        remove(s.id, &AuthSource::SavedKey).unwrap();
        assert!(services::active().is_empty());
    }
}
