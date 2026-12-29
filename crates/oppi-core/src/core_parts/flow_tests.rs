#[path = "wire_tests.rs"]
mod wire;
use super::*;
use std::net::TcpListener;

struct Local {
    root: PathBuf,
}
impl Local {
    fn new() -> Self {
        cloud::ENV.with(|map| {
            map.borrow_mut().extend(
                [
                    (
                        "OPPI_GOOGLE_CLIENT_ID",
                        "fixture.apps.googleusercontent.com",
                    ),
                    ("OPPI_GOOGLE_CLIENT_SECRET", "fixture-client-secret"),
                    ("GOOGLE_CLOUD_PROJECT", "project-one"),
                    ("GOOGLE_CLOUD_LOCATION", "global"),
                    ("COREWEAVE_PROJECT", "oppi-team/coding"),
                    ("SNOWFLAKE_ACCOUNT", "org-account"),
                    ("AZURE_TENANT_ID", "organizations"),
                    ("AZURE_OPENAI_RESOURCE_NAME", "my-resource"),
                    ("ANTHROPIC_FOUNDRY_RESOURCE", "my-foundry"),
                    ("ANTHROPIC_AWS_WORKSPACE_ID", "wrkspc_01AWS"),
                    ("ANTHROPIC_GOOGLE_CLOUD_PROJECT", "project-one"),
                    ("ANTHROPIC_GOOGLE_CLOUD_WORKSPACE_ID", "wrkspc_01GCP"),
                    ("CLOUDFLARE_ACCOUNT_ID", "fixture"),
                    ("CLOUDFLARE_GATEWAY_ID", "gateway"),
                    ("AWS_REGION", "us-west-2"),
                ]
                .map(|(k, v)| (k.to_owned(), v.to_owned())),
            )
        });
        let root = std::env::temp_dir().join(format!("oppi-auth-{}", secret_value().unwrap()));
        fs::create_dir(&root).unwrap();
        TEST_PATH.with(|p| p.replace(Some(root.join("accounts"))));
        Self { root }
    }

    fn serve(&self, replies: Vec<(u16, Value)>) -> std::thread::JoinHandle<Vec<String>> {
        self.serve_bytes(
            replies
                .into_iter()
                .map(|(s, v)| (s, v.to_string().into_bytes()))
                .collect(),
        )
    }

    fn serve_bytes(&self, replies: Vec<(u16, Vec<u8>)>) -> std::thread::JoinHandle<Vec<String>> {
        self.serve_with(replies, |_| {})
    }

    fn serve_with(
        &self,
        replies: Vec<(u16, Vec<u8>)>,
        mut before_reply: impl FnMut(usize) + Send + 'static,
    ) -> std::thread::JoinHandle<Vec<String>> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        FIXTURE.with(|b| b.replace(Some(format!("http://{}", listener.local_addr().unwrap()))));
        std::thread::spawn(move || {
            let mut requests = vec![];
            for (status, reply) in replies {
                let start = Instant::now();
                let (mut socket, _) = loop {
                    match listener.accept() {
                        Ok(pair) => break pair,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            std::thread::sleep(Duration::from_millis(2))
                        }
                        Err(e) => panic!("missing loopback request {}: {e}", requests.len()),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut request).unwrap() > 0);
                }
                let len = request
                    .lines()
                    .find_map(|s| {
                        s.to_ascii_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or_default();
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                request.push_str(&String::from_utf8(body).unwrap());
                let account = if request.starts_with("GET /api.fireworks.ai/verifyApiKey ") {
                    "x-fireworks-account-id: accounts/test-org\r\n"
                } else {
                    ""
                };
                before_reply(requests.len());
                requests.push(request);
                write!(socket,"HTTP/1.1 {status} Fixture\r\n{account}anthropic-ratelimit-requests-remaining: 99\r\nanthropic-ratelimit-tokens-remaining: 12000\r\nanthropic-ratelimit-input-tokens-remaining: 8000\r\nanthropic-ratelimit-output-tokens-remaining: 4000\r\nx-ratelimit-remaining-requests: 77\r\nx-ratelimit-remaining-tokens: 5000\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",reply.len()).unwrap();
                socket.write_all(&reply).unwrap();
            }
            requests
        })
    }
}
impl Drop for Local {
    fn drop(&mut self) {
        cloud::ENV.with(|m| m.borrow_mut().clear());
        FIXTURE.with(|b| b.replace(None));
        TEST_PATH.with(|p| p.replace(None));
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn secret(
    config: &DirectModelProviderConfig,
    rejected: Option<&str>,
) -> Result<String, RuntimeError> {
    resolve(
        config.kind,
        &config.auth_source,
        rejected,
        &LoginPin::default(),
    )
    .map_err(auth_error)
}

fn config(id: &str, source: AuthSource) -> DirectModelProviderConfig {
    let p = PiProvider::find(id).unwrap();
    serde_json::from_value(json!({"kind":id,"model":p.spec().initial,"authSource":source})).unwrap()
}

// Disposable test identity. Only its public key and signature are present.
const IDENTITY: &str = "eyJhbGciOiJSUzI1NiIsImtpZCI6ImxvY2FsIn0.eyJpc3MiOiJodHRwczovL2F1dGgub3BlbmFpLmNvbSIsInN1YiI6ImxvY2FsLWFjY291bnQiLCJhdWQiOiJvYWlhcHBfZml4dHVyZSIsIm5vbmNlIjoidGVzdC1ub25jZSIsImV4cCI6NDEwMjQ0NDgwMCwiaWF0Ijo1MDB9.XUpsgwrJfyP12PpXfLqbaHlCN6XdJsQWmduvoR-uSR77zDmlf3ObPY9-V4yoF5svZ7E_Cpz5pMc-PWhcFnu0nziCcxQhZ9OCH1uTGcxdfCjyrsjgT_Y-vlVLYlmxhbeFgx5uHUi_ZBsyYcZxfDpgtYSz9pPffStKIImBwvbwXCTbjQcq0yL35UrKbOBIc9o3ut7IFS9n2pxX1jyRp75bPO9-JsWuxjHhzVYxikJ5Kl3R0ZlCL3QHhG2v5We_c3QOd7j1myMmeEc6Dsv_hqzrzNYnQUptgRFefcOw8-EBtPAE4cpbKadyNM0mnEGg6uNyGh61V9KZrQSNd7kLxi-k2A";
fn keys() -> Value {
    serde_json::from_str(r#"{"keys":[{"kid":"local","kty":"RSA","n":"usEiqmZ49peBOyT4tuNbSUBIPFt4bDI6ww4YObIbGNW1K8T4ge308buazWy6FJN2o63i4WbserdefT9-VOiKFAwB8K9LOw8nAru-ZO98T8uaER9b8ojU-nyaW8CMyi7UATrM6QEDtK4_u76cX3B203sbNw-NWvjpakds3PD37QiDnJjUp8ZXFWw0lIrlujce_R0hFgzP1yTZ40B24GR9hx3eRpuu3qR45apWBe7ah0Q7V5stbre8SDoDfJ4trbq8vF9Wtj-9cXo0xeVeWrXlW0KtYONp4rjGPeocKkHJ_oiZO7RoUAicgAo31vXhKsKTx2iQM0RXUTn-efOeOsBDJQ","e":"AQAB"}]}"#).unwrap()
}

#[cfg(windows)]
#[test]
fn claude_file_approval_is_private_exact_and_revocable() {
    let _local = Local::new();
    let saved = json!({"access": "saved-login"});
    update_store(&storage_path(), |data| {
        data["accounts"]["openai"]["studio"] = saved.clone();
        Ok(())
    })
    .unwrap();
    let file = json!({"path":"C:/Apps/claude.exe","sha256":"a".repeat(64)});
    assert!(!claude_code_approved(&file).unwrap());
    set_claude_code_approval(file.clone()).unwrap();
    assert!(claude_code_approved(&file).unwrap());
    let on_disk = fs::read(storage_path()).unwrap();
    assert!(!String::from_utf8_lossy(&on_disk).contains("claude.exe"));
    for (field, replacement) in [
        ("path", "C:/Other/claude.exe".into()),
        ("sha256", "b".repeat(64)),
    ] {
        let mut changed = file.clone();
        changed[field] = json!(replacement);
        assert!(!claude_code_approved(&changed).unwrap());
    }
    bridge::forget_claude_code_approval().unwrap();
    assert!(!claude_code_approved(&file).unwrap());
    assert_eq!(
        read_store(&storage_path()).unwrap()["accounts"]["openai"]["studio"],
        saved
    );
}

#[test]
fn signed_identity_binds_client_nonce_and_expiry() {
    assert_eq!(
        verify_id(
            IDENTITY,
            "oaiapp_fixture",
            Some("test-nonce"),
            &keys(),
            1000
        )
        .unwrap(),
        "local-account"
    );
    for (client, nonce, time) in [
        ("wrong", "test-nonce", 1000),
        ("oaiapp_fixture", "wrong", 1000),
        ("oaiapp_fixture", "test-nonce", 4102444800),
    ] {
        assert!(verify_id(IDENTITY, client, Some(nonce), &keys(), time).is_err());
    }
    let tampered = format!("{}.AA", IDENTITY.rsplit_once('.').unwrap().0);
    assert!(verify_id(&tampered, "oaiapp_fixture", None, &keys(), 1000).is_err());
}

#[test]
fn codex_device_exchanges_once_and_handles_pending_or_expired_codes() {
    let local = Local::new();
    let server = local.serve(vec![
        (
            200,
            json!({"device_auth_id":"fixture-id","user_code":"ABCD-0123","interval":"2"}),
        ),
        (403, json!({})),
        (404, json!({})),
        (
            400,
            json!({"error":{"code":"deviceauth_authorization_pending"}}),
        ),
        (429, json!({"error":"slow_down"})),
        (
            200,
            json!({"authorization_code":"approved","code_verifier":"from-auth-service"}),
        ),
        (
            200,
            json!({"access_token":"access","refresh_token":"refresh","expires_in":3600}),
        ),
    ]);
    let client = "registered-oppi";
    let mut device = CodexDevice::start(client).unwrap();
    assert_eq!(device.user_code, "ABCD-0123");
    for _ in 0..4 {
        assert!(device.poll(client).unwrap().is_none());
    }
    assert_eq!(device.interval, Duration::from_secs(7));
    assert_eq!(
        device.poll(client).unwrap().unwrap()["access_token"],
        "access"
    );
    assert!(device.poll(client).unwrap_err().contains("expired"));
    let sent = server.join().unwrap();
    assert!(sent[0].contains(client) && sent[1].contains("fixture-id"));
    assert!(
        sent[6].contains("client_id=registered-oppi")
            && sent[6].contains("code_verifier=from-auth-service")
            && sent[6].contains("deviceauth%2Fcallback")
    );
}

#[test]
fn plan_catalog_uses_the_selected_profile_and_keeps_tools_inside_oppi() {
    let local = Local::new();
    let grant = Grant {
        id: "openai".into(),
        profile: "work".into(),
        previous: Value::Null,
        credentials: json!({"clientId":"oaiapp_fixture","access":"plan-key","expires":i64::MAX,"refresh":"plan-refresh","scope":DIRECT,"sub":"alice"}),
    };
    let (id, source) = grant.save().unwrap();
    save_key(&id, "unrelated-key").unwrap();
    let server=local.serve(vec![
        (200,json!({"models":[{"slug":"gpt-6-luna","visibility":"hidden"},
            {"slug":"gpt-6.3-astra","visibility":"list","display_name":"Astra plan"},
            {"slug":"gpt-6.3-astra","visibility":"list"},{"slug":"invalid","visibility":"list"}]})),
        (429,json!({"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"plan-key"}}))
    ]);
    let models = provider_models(
        DirectModelProviderKind::Catalog(PiProvider::find("openai").unwrap()),
        &source,
        None,
        Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].display_name, "Astra plan");
    let mut cfg = config(&id, source);
    cfg.model = models[0].id.clone();
    cfg.max_output_tokens = Some(1024);
    let mut provider = model_provider(
        Some(cfg),
        vec![],
        vec![ToolDefinition {
            name: "echo".into(),
            ..Default::default()
        }],
        None,
    )
    .unwrap();
    let request = ModelRequest {
        images: Default::default(),
        thread_id: "thread".into(),
        turn_id: "turn".into(),
        history: vec![],
        input: "hi".into(),
        continuation: 0,
    };
    let error = provider.next_step(&request, None).err().unwrap();
    assert!(
        !error.message.contains("plan-key")
            && error.message.contains("429")
            && error.message.contains("https://chatgpt.com/settings/usage")
    );
    let sent = server.join().unwrap();
    assert!(sent[0].starts_with("GET /api.openai.com/v1/models "));
    assert!(sent[1].starts_with("POST /api.openai.com/v1/responses "));
    assert!(
        sent.iter()
            .all(|msg| msg.contains("Bearer plan-key") && !msg.contains("unrelated-key"))
    );
    let data: Value = serde_json::from_str(sent[1].split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(data["store"], false);
    assert_eq!(data["stream"], true);
    assert_eq!(data["input"][0]["type"], "additional_tools");
    assert!(data.get("max_output_tokens").is_none());
    let registry=Runtime::default().list_model_registry(serde_json::from_value(json!({"provider":"openai","providerModels":models,"availableOnly":true,"authSource":{"account":"work"}})).unwrap());
    assert_eq!(registry.items, models);
}

#[test]
fn manual_links_keep_the_same_callback_and_pkce_without_saved_identity_hints() {
    let _local = Local::new();
    update_store(&storage_path(), |data| {
        data["accounts"]["openai"]["studio"] =
            json!({"clientId":"oaiapp_fixture","idToken":"user-private","access":"private-access"});
        Ok(())
    })
    .unwrap();
    for id in [
        "openai",
        "google",
        "google-vertex",
        "anthropic-google",
        "snowflake",
    ] {
        let flow = BrowserLogin::start(id, "studio", 45207).unwrap();
        let link = flow.manual_link();
        assert!(link.starts_with("https://"));
        assert!(link.contains("code_challenge_method=S256"));
        assert!(link.contains(&format!("state={}", flow.state)));
        assert!(
            !link.contains("private") && !link.contains("hint") && !link.contains(&flow.verifier)
        );
        if id == "openai" {
            assert!(
                flow.redirect_location()
                    .contains("id_token_hint=user-private")
            );
            assert!(link.contains("client_id=oaiapp_fixture"));
        }
        let response = format!("{}?code=returned&state={}", flow.redirect, flow.state);
        assert!(flow.accepts(&response));
        assert!(!flow.accepts(&response.replace("45207", "45208")));
        assert!(!flow.accepts(&response.replace(&flow.state, "unrelated")));
        assert!(!flow.accepts(&format!("{response}&state=second")));
        assert!(!flow.accepts("returned"));
    }
}

#[test]
fn chatgpt_registration_rotation_and_isolated_signout() {
    let local = Local::new();
    let fixture=local.serve(vec![
        (200,json!({"access_token":"access-one","refresh_token":"rotating-one","id_token":IDENTITY,"expires_in":3600,"scope":DIRECT})),
        (200,keys()),
        (200,json!({"access_token":"access-two","refresh_token":"rotating-two","expires_in":3600,"scope":DIRECT})),
        (200,json!({})),
    ]);
    let mut flow = BrowserLogin::start("openai", "work", 45201).unwrap();
    assert!(flow.redirect_location().contains("agent_name_hint=OPPi"));
    assert!(flow.redirect_location().contains("dynamic_agent_client"));
    flow.nonce = "test-nonce".into();
    let callback = format!(
        "/auth/callback?code=local&state={}&client_id=oaiapp_fixture",
        flow.state
    );
    assert!(flow.accepts(&callback));
    for wrong in [
        "/auth/callback?code=wrong&state=stale",
        "/empty",
        "/auth/callback?state=test&state=test&code=twice",
    ] {
        assert!(!flow.accepts(wrong));
    }
    assert!(!flow.accepts(&format!("{callback}&code=duplicate")));
    assert!(!flow.accepts(&format!("/auth/callback?state={}", flow.state)));
    let grant = flow.finish(&callback).unwrap();
    assert!(!present("openai", &AuthSource::Account("work".into())));
    let (id, source) = grant.save().unwrap();
    let cfg = config(&id, source.clone());
    save_key("openai", "separate-key").unwrap();
    assert_eq!(secret(&cfg, None).unwrap(), "access-one");
    assert_eq!(secret(&cfg, Some("access-one")).unwrap(), "access-two");
    assert_eq!(secret(&cfg, Some("access-one")).unwrap(), "access-two");
    assert!(remove(&id, &source).unwrap().contains("Removed"));
    assert!(secret(&cfg, None).is_err());
    assert_eq!(
        secret(&config("openai", AuthSource::SavedKey), None).unwrap(),
        "separate-key"
    );
    let later = BrowserLogin::start("openai", "work", 45202).unwrap();
    assert!(
        later
            .redirect_location()
            .contains("client_id=oaiapp_fixture")
    );
    assert!(!later.redirect_location().contains("agent_name_hint"));
    assert!(!later.redirect_location().contains("id_token_hint"));
    let other = format!(
        "/auth/callback?code=x&state={}&client_id=other",
        later.state
    );
    assert!(later.finish(&other).is_err());
    let requests = fixture.join().unwrap();
    assert!(
        requests[0].contains("code_verifier=") && requests[0].contains("client_id=oaiapp_fixture")
    );
    assert!(requests[2].contains("refresh_token=rotating-one"));
    assert!(requests[3].contains("token=rotating-two"));
}
#[test]
fn chatgpt_retry_reuses_registration_but_identity_alone_never_allows_billing() {
    let local = Local::new();
    let fixture=local.serve(vec![
        (400,json!({"error":"invalid_grant"})),
        (200,json!({"id_token":IDENTITY,"scope":"openid profile"})),(200,keys()),
        (200,json!({"id_token":IDENTITY,"scope":DIRECT,"access_token":"active","refresh_token":"renew","expires_in":600})),(200,keys()),
        (503,json!({})),(200,json!({"scope":"openid"}))
    ]);
    let profile = AuthSource::Account("work".into());
    let cfg = config("openai", profile.clone());
    save_key("openai", "unrelated").unwrap();
    for index in 0..3 {
        let mut flow = BrowserLogin::start("openai", "work", 45201).unwrap();
        flow.nonce = "test-nonce".into();
        assert_eq!(
            flow.redirect_location()
                .contains("client_id=oaiapp_fixture"),
            index > 0
        );
        assert_eq!(
            flow.redirect_location().contains("prompt=consent"),
            index == 2
        );
        let path = format!(
            "/auth/callback?code=local&state={}&client_id=oaiapp_fixture",
            flow.state
        );
        let saved = flow.finish(&path).unwrap().save();
        if index < 2 {
            assert!(saved.unwrap_err().contains("/login account openai work"));
            assert!(saved_sources().unwrap().contains(&(
                "openai".to_owned(),
                profile.clone(),
                true
            )));
            assert!(!present("openai", &profile));
            assert!(secret(&cfg, None).is_err());
        } else {
            saved.unwrap();
        }
    }
    assert!(secret(&cfg, Some("active")).is_err());
    assert_eq!(secret(&cfg, None).unwrap(), "active");
    assert!(secret(&cfg, Some("active")).is_err());
    assert!(!present("openai", &profile));
    remove("openai", &profile).unwrap();
    assert_eq!(
        saved_sources().unwrap(),
        [("openai".to_owned(), AuthSource::SavedKey, false)]
    );
    assert_eq!(fixture.join().unwrap().len(), 7);
}

#[test]
fn openrouter_pkce_rejects_bad_callbacks_and_never_uses_a_saved_key_as_a_fallback() {
    let local = Local::new();
    let flow = || BrowserLogin::start("openrouter", "home", 41071).unwrap();
    for bad in [
        "http://evil.invalid/oauth/callback?code=x",
        "/oauth/callback?code=x",
        "/auth/callback?code=x",
    ] {
        assert!(flow().finish(bad).is_err());
    }
    let login = flow();
    let invalid = format!("{}?code=one&code=two", login.redirect);
    assert!(login.finish(&invalid).is_err());
    let login = flow();
    let challenge = URL_SAFE_NO_PAD.encode(ring::digest::digest(
        &ring::digest::SHA256,
        login.verifier.as_bytes(),
    ));
    assert!(login.redirect_location().contains(&challenge));
    assert!(!login.accepts("/oauth/callback?code=wrong"));
    assert!(login.accepts(&format!("{}?code=valid", login.redirect.path())));
    let redirect = format!("{}?code=valid", login.redirect);
    assert!(!login.accepts(&redirect.replace("41071", "42071")));
    assert!(!login.accepts(&invalid));
    assert!(login.accepts(&redirect));
    let fixture = local.serve(vec![(200, json!({"key":"issued-once"}))]);
    let (id, source) = login.finish(&redirect).unwrap().save().unwrap();
    let cfg = config(&id, source.clone());
    assert_eq!(secret(&cfg, None).unwrap(), "issued-once");
    assert!(secret(&cfg, Some("issued-once")).is_err());
    assert!(fixture.join().unwrap()[0].contains("code_verifier"));
    remove(&id, &source).unwrap();
    assert!(secret(&cfg, None).is_err());
}

#[test]
fn openrouter_display_code_does_not_bind_a_listener_or_replace_a_key_on_failure() {
    let local = Local::new();
    let code_flow = || BrowserLogin::start("openrouter", "travel", 0).unwrap();
    let login = code_flow();
    let auth = &login.authorize;
    assert_eq!(auth.origin().ascii_serialization(), "https://openrouter.ai");
    assert_eq!(auth.path(), "/auth");
    let params = auth.query_pairs().collect::<BTreeMap<_, _>>();
    assert_eq!(params.len(), 3);
    assert_eq!(params["key_label"], "OPPi");
    assert_eq!(params["code_challenge_method"], "S256");
    let challenge = URL_SAFE_NO_PAD.encode(ring::digest::digest(
        &ring::digest::SHA256,
        login.verifier.as_bytes(),
    ));
    assert_eq!(params["code_challenge"], challenge);
    let verifier = login.verifier.clone();
    for invalid in [
        "",
        "code with space",
        "https://unrelated.invalid/?code=abc",
        "sk-or-v1-veryprivatekey",
        "http://127.0.0.1:4122/callback?code=x",
    ] {
        assert!(!login.accepts(invalid));
    }
    assert!(login.accepts("fixture-code-1234"));
    let fixture = local.serve(vec![
        (200, json!({"key":"issued-to-travel"})),
        (400, json!({"error":{"message":"do-not-show"}})),
    ]);
    let (id, source) = login.finish("fixture-code-1234").unwrap().save().unwrap();
    let new = code_flow();
    assert_ne!(new.verifier, verifier);
    assert!(
        new.finish("expired-code")
            .is_err_and(|e| !e.contains("do-not-show"))
    );
    assert_eq!(
        secret(&config(&id, source.clone()), None).unwrap(),
        "issued-to-travel"
    );
    let sent = fixture.join().unwrap();
    assert!(sent[0].starts_with("POST /openrouter.ai/api/v1/auth/keys "));
    assert!(sent[0].contains(&verifier) && sent[0].contains("fixture-code-1234"));
    assert!(!sent[1].contains(&verifier) && !sent[1].contains("issued-to-travel"));
    remove(&id, &source).unwrap();
}

#[test]
fn device_flows_handle_pending_slow_down_refresh_and_terminal_errors() {
    let local = Local::new();
    for (id, host) in [
        ("kimi-coding", "kimi.com"),
        ("kimi-code-global", "kimi.ai"),
        ("xai", "grok.com"),
        ("radius", "radius.pi.dev"),
        ("azure", "microsoft.com"),
        ("anthropic-foundry", "microsoft.com"),
        ("kilo", "uts.kiloapps.io"),
    ] {
        let mut replies = vec![
            (
                200,
                json!({"user_code":"ABC-123","device_code":"opaque","interval":1,"expires_in":600,"verification_uri":format!("https://{host}/activate")}),
            ),
            (400, json!({"error":"authorization_pending"})),
            (400, json!({"error":"slow_down"})),
            (
                200,
                json!({"access_token":"access-one","refresh_token":"refresh-one","expires_in":300}),
            ),
        ];
        let mut next =
            json!({"access_token":"renewed","refresh_token":"refresh-two","expires_in":3600});
        if id == "xai" {
            next.as_object_mut().unwrap().remove("refresh_token");
        }
        if id == "kimi-coding" {
            replies.extend([(429, json!({"error":"busy"})), (503, json!({}))]);
        }
        replies.push((200, next));
        replies.push((401, json!({"error_description":"SECRET_MUST_NOT_LEAK"})));
        if id == "kilo" {
            replies.push((200, json!({})));
        }
        let fixture = local.serve(replies);
        let mut flow =
            DeviceLogin::with_client(id, "home", "oppi-fixture".into(), false, None).unwrap();
        assert!(flow.poll().unwrap().is_none());
        assert!(flow.poll().unwrap().is_none());
        assert_eq!(flow.interval, Duration::from_secs(6));
        let (_, source) = flow.poll().unwrap().unwrap().save().unwrap();
        let cfg = config(id, source.clone());
        assert_eq!(secret(&cfg, None).unwrap(), "access-one");
        update_store(&storage_path(), |s| {
            s["accounts"][id]["home"]["expires"] = json!(0);
            Ok(())
        })
        .unwrap();
        assert_eq!(secret(&cfg, None).unwrap(), "renewed");
        let err = secret(&cfg, Some("renewed")).unwrap_err();
        assert!(!err.message.contains("SECRET_MUST_NOT_LEAK"));
        if matches!(id, "kimi-coding" | "kimi-code-global") {
            assert!(!present(id, &source));
        }
        remove(id, &source).unwrap();
        let requests = fixture.join().unwrap();
        if id == "anthropic-foundry" {
            assert!(requests[0].contains("ai.azure.com") && requests[0].contains("offline_access"));
            assert!(!requests[0].contains("cognitiveservices"));
        }
        assert!(requests[0].contains("client_id=oppi-fixture"));
        if id == "kimi-coding" {
            assert!(
                requests[4..7]
                    .iter()
                    .all(|r| r.contains("refresh_token=refresh-one"))
            );
        }
        if id == "xai" {
            assert!(requests[5].contains("refresh_token=refresh-one"));
        }
    }
}

#[test]
fn replacing_a_device_login_never_inherits_a_different_accounts_refresh_token() {
    let local = Local::new();
    update_store(&storage_path(), |s| {
        s["accounts"]["xai"]["work"] =
            json!({"access":"first","refresh":"do-not-inherit","expires":i64::MAX});
        Ok(())
    })
    .unwrap();
    let server=local.serve(vec![
        (200,json!({"user_code":"ABC","device_code":"test","verification_uri":"https://grok.com/device"})),
        (428,json!({"error":{"code":"authorization_pending"}})),
        (200,json!({"access_token":"different-account","expires_in":900})),
    ]);
    let mut flow =
        DeviceLogin::with_client("xai", "work", "test-client".into(), false, None).unwrap();
    assert!(flow.poll().unwrap().is_none());
    assert!(flow.poll().is_err());
    assert_eq!(
        secret(&config("xai", AuthSource::Account("work".into())), None).unwrap(),
        "first"
    );
    assert!(
        server
            .join()
            .unwrap()
            .iter()
            .all(|s| !s.contains("do-not-inherit"))
    );
}

#[test]
fn secret_storage_is_atomic_and_opaque_and_preserves_a_bad_store() {
    let _local = Local::new();
    for value in ["", "sk-ant-oat01-disallowed", "!malicious", "x\ny"] {
        assert!(save_key("anthropic", value).is_err());
    }
    save_key("anthropic", "local-fixture-private").unwrap();
    let path = storage_path();
    #[cfg(windows)]
    assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains("local-fixture-private"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        saved_sources().unwrap(),
        [("anthropic".into(), AuthSource::SavedKey, false)]
    );
    fs::write(&path, "unrecognized").unwrap();
    assert!(save_key("openrouter", "another").is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "unrecognized");
}
