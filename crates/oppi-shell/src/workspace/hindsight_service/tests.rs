use super::*;

// Simulate Docker state, including failures after the previous instance has
// stopped. The normal Rust suite never depends on a local Docker daemon.
#[derive(Default)]
struct Fixture {
    calls: Vec<String>,
    services: BTreeMap<String, Value>,
    volumes: BTreeMap<String, Value>,
    fail: &'static str,
    phases: Vec<&'static str>,
}

const OLD: &str = "images.hindsight.ai/hindsight@sha256:469ca4b49bf3863ec383cc0c509483bb58180def7c6ae0e6a592dc27369c9ff5";
fn id(n: u32) -> String {
    format!("{n:064x}")
}
fn instance(id: &str, image: &str, tag: &str, volume: &str, previous: &str) -> Value {
    json!({"id":id,"owner":"hindsight-v1","previous":previous,"version":tag,"image":image,"running":true,
        "network":"bridge","auto":false,"privileged":false,
        "ports":{"8888/tcp":[{"HostIp":"127.0.0.1","HostPort":"8888"}]},
        "mounts":[{"Type":"volume","Name":volume,"Destination":"/home/hindsight/.pg0","RW":true}]})
}
fn store(tag: &str) -> Value {
    json!({"owner":"hindsight-v1","version":tag,"driver":"local","options":null})
}
fn old() -> Fixture {
    let mut f = Fixture::default();
    f.volumes.insert(VOLUME.into(), store(""));
    f.services
        .insert(NAME.into(), instance(&id(1), OLD, "", VOLUME, ""));
    f
}
fn action(host: &mut Fixture, verb: &str, args: &[&str]) -> Result<String, String> {
    manage(host, parse(verb, args)?)
}
fn installed(f: &Fixture) -> &Value {
    &f.services[NAME]
}
impl Host for Fixture {
    fn progress(&mut self, phase: &'static str) {
        self.phases.push(phase);
    }
    fn docker(&mut self, a: &[&str]) -> Result<String, String> {
        let line = a.join(" ");
        self.calls.push(line.clone());
        if !self.fail.is_empty() && line.starts_with(self.fail) {
            return Err("Simulated failure".into());
        }
        let field = |prefix: &str| a.iter().find_map(|s| s.strip_prefix(prefix)).unwrap();
        let find = |id: &str| {
            self.services
                .iter()
                .find(|(_, s)| s["id"] == id)
                .unwrap()
                .0
                .to_string()
        };
        Ok(match a {
            ["container", "ls", "-a", ..] => {
                self.services.keys().cloned().collect::<Vec<_>>().join("\n")
            }
            ["container", "ls", "-aq", ..] => self
                .services
                .values()
                .filter(|s| s["mounts"][0]["Name"] == field("volume="))
                .map(|s| s["id"].as_str().unwrap())
                .collect::<Vec<_>>()
                .join("\n"),
            ["container", "inspect", .., name] => self.services[*name].to_string(),
            ["volume", "ls", ..] => self.volumes.keys().cloned().collect::<Vec<_>>().join("\n"),
            ["volume", "inspect", .., name] => self.volumes[*name].to_string(),
            ["volume", "create", .., name] => {
                assert!(
                    self.volumes
                        .insert(name.to_string(), store(field("ai.oppi.hindsight.version=")))
                        .is_none()
                );
                name.to_string()
            }
            ["image", "pull", ..] => String::new(),
            ["image", "inspect", .., image] => {
                let (tag, digest) = match *image {
                    OLD => ("1.3.0", OLD.to_owned()),
                    IMAGE => ("1.3.2", IMAGE.to_owned()),
                    _ => (
                        "1.3.12",
                        format!("images.hindsight.ai/hindsight@sha256:{}", "a".repeat(64)),
                    ),
                };
                json!({"version":tag,"digests":[digest]}).to_string()
            }
            ["container", "create", .., image] => {
                let key = id(self.services.len() as u32 + 1);
                let mut s = instance(
                    &key,
                    image,
                    field("ai.oppi.hindsight.version="),
                    field("type=volume,source=").split(',').next().unwrap(),
                    field("ai.oppi.previous="),
                );
                if let Some(model) = a.iter().find_map(|s| s.strip_prefix("ai.oppi.model=")) {
                    s["model"] = json!(model);
                }
                s["running"] = json!(false);
                assert!(self.services.insert(NAME.into(), s).is_none());
                key
            }
            ["container", "rename", id, name] => {
                let s = self.services.remove(&find(id)).unwrap();
                assert!(self.services.insert(name.to_string(), s).is_none());
                String::new()
            }
            ["container", op @ ("start" | "stop"), id] => {
                let key = find(id);
                self.services.get_mut(&key).unwrap()["running"] = json!(*op == "start");
                String::new()
            }
            ["run", ..] => {
                assert_eq!(installed(self)["running"], false);
                assert!(line.contains("--network none --read-only"));
                assert!(line.contains("target=/source,readonly,volume-nocopy"));
                assert!(!line.contains("type=bind"));
                String::new()
            }
            _ => panic!("Unexpected Docker operation {a:?}"),
        })
    }
    fn ready(&mut self) -> Result<(), String> {
        assert_eq!(installed(self)["running"], true);
        if self.fail == "health" && installed(self)["image"] == IMAGE {
            Err("Unavailable".into())
        } else {
            Ok(())
        }
    }
    fn banks(&mut self) -> Result<Banks, String> {
        let changed = self.fail == "counts" && installed(self)["image"] == IMAGE;
        Ok(BTreeMap::from([
            ("private bank".into(), if changed { 0 } else { 15 }),
            ("another".into(), 3),
        ]))
    }
}
#[test]
fn maintenance_has_a_bounded_wait_even_if_the_docker_client_stalls() {
    // Use this test binary as a platform-independent stand-in for a stuck CLI.
    const CHILD: &str = "OPPI_TEST_STALLED_CLI";
    if env::var_os(CHILD).is_some() {
        std::thread::sleep(Duration::from_secs(8));
        return;
    }
    let exe = env::current_exe().unwrap();
    let mut child = Command::new(&exe);
    child.arg("maintenance_has_a_bounded_wait").env(CHILD, "1");
    let started = Instant::now();
    let error = bounded_output(&mut child, Duration::from_millis(100)).unwrap_err();
    assert!(error.contains("time"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
    let out = bounded_output(Command::new(exe).arg("--list"), Duration::from_secs(5)).unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("maintenance_has_a_bounded_wait"));
}

#[test]
fn progress_distinguishes_download_copy_and_recovery() {
    let mut f = old();
    action(&mut f, "update", &[]).unwrap();
    assert!(f.phases.is_empty());
    action(&mut f, "update", &["--yes"]).unwrap();
    assert_eq!(
        f.phases,
        ["Checking", "Stopping", "Copying", "Starting", "Verifying"]
    );
    let mut f = old();
    f.fail = "health";
    assert!(action(&mut f, "update", &["--yes"]).is_err());
    assert!(f.phases.contains(&"Recovering"));
}

#[test]
fn model_suggestions_respect_the_account_and_keep_secrets_out_of_commands() {
    let guide = model::guide("github-copilot", ["claude-haiku-5.5"].into_iter());
    assert!(guide.contains("model copilot claude-haiku-5.5  ← suggested"));
    assert!(
        model::guide("google-ai-ultra", std::iter::empty())
            .contains("model gemini gemini-3.1-flash-lite  ← suggested")
    );
    assert_eq!(
        model::copilot_pick(&["claude-haiku-5.5", "gpt-6-luna"]),
        Some("gpt-6-luna")
    );
    assert_eq!(model::copilot_pick(&["unpriced-private"]), None);
    for (provider, id, credential) in [
        ("openai", "gpt-6-luna", "HINDSIGHT_API_LLM_API_KEY"),
        ("copilot", "gpt-6-luna", "COPILOT_GITHUB_TOKEN"),
        ("anthropic", "claude-haiku-5-5", "HINDSIGHT_API_LLM_API_KEY"),
        (
            "gemini",
            "gemini-3.1-flash-lite",
            "HINDSIGHT_API_LLM_API_KEY",
        ),
    ] {
        let model = model::parse(&[provider]).unwrap().unwrap();
        assert_eq!(model.id, id);
        let args = model::docker_args(Some(&model)).unwrap();
        assert!(args.contains(&credential.to_string()));
        assert!(args.contains(&"HINDSIGHT_API_SKIP_LLM_VERIFICATION=true".to_string()));
        assert!(!args.iter().any(|arg| arg.contains("_KEY=")
            || arg.contains("_TOKEN=")
            || arg.contains("type=bind")));
    }
    for id in [
        "--yes",
        "../other",
        "https://secret",
        "sk-hidden",
        "a b",
        "ghp_secret",
        "foo=bar",
    ] {
        assert!(model::parse(&["openai", id]).is_err());
    }
    assert!(model::parse(&["unknown"]).is_err());
    assert!(model::parse(&["off", "extra"]).is_err());
}

#[test]
fn only_the_hindsight_login_can_be_mounted_for_chatgpt() {
    let mut shape = instance(&id(1), IMAGE, &bundled_version(), VOLUME, "");
    shape["model"] = json!("chatgpt gpt-6-luna");
    assert!(owned_container(&shape.to_string()).is_err());
    shape["mounts"].as_array_mut().unwrap().push(json!({
        "Type":"bind","Source":model::login_dir().unwrap(),"Destination":model::DEST,"RW":true
    }));
    assert!(owned_container(&shape.to_string()).is_ok());
    shape["mounts"][1]["Source"] = json!("/other");
    assert!(owned_container(&shape.to_string()).is_err());
}

#[test]
fn changing_models_keeps_the_old_volume_and_updates_preserve_the_model() {
    let mut f = Fixture::default();
    action(&mut f, "start", &["--yes"]).unwrap();
    assert!(
        check_fact_model(&mut f)
            .unwrap_err()
            .contains("/memory model")
    );
    action(&mut f, "model", &["ollama", "qwen3:8b", "--yes"]).unwrap();
    assert_eq!(installed(&f)["model"], "ollama qwen3:8b");
    assert!(check_fact_model(&mut f).is_ok());
    assert_ne!(installed(&f)["mounts"][0]["Name"], VOLUME);
    assert!(
        f.calls
            .iter()
            .any(|s| s.contains("HINDSIGHT_API_LLM_BASE_URL=http://host.docker.internal:11434/v1"))
    );
    action(&mut f, "update", &["1.3.12", "--yes"]).unwrap();
    assert_eq!(installed(&f)["model"], "ollama qwen3:8b");
    action(&mut f, "model", &["off", "--yes"]).unwrap();
    assert!(installed(&f)["model"].is_null());
    action(&mut f, "rollback", &["--yes"]).unwrap();
    assert_eq!(installed(&f)["model"], "ollama qwen3:8b");
    let mut new = Fixture::default();
    action(&mut new, "model", &["ollama", "--yes"]).unwrap();
    assert_eq!(installed(&new)["model"], "ollama gemma3:12b");
}

#[test]
fn local_setup_is_loopback_only_and_does_not_mount_project_data() {
    let mut f = Fixture::default();
    action(&mut f, "start", &["--yes"]).unwrap();
    let create = f
        .calls
        .iter()
        .find(|s| s.starts_with("container create"))
        .unwrap();
    assert!(create.ends_with(IMAGE) && create.contains("127.0.0.1:8888:8888"));
    assert!(!create.contains("type=bind") && create.contains("HINDSIGHT_API_LLM_PROVIDER=none"));
    assert_eq!(installed(&f)["running"], true);
    f.calls.clear();
    action(&mut f, "start", &["--yes"]).unwrap();
    assert!(
        !f.calls
            .iter()
            .any(|a| a.starts_with("container start") || a.contains("create"))
    );
    let mut legacy = old();
    legacy.services.get_mut(NAME).unwrap()["running"] = json!(false);
    assert!(
        action(&mut legacy, "start", &["--yes"])
            .unwrap()
            .contains("/memory update")
    );
    assert_eq!(installed(&legacy)["image"], OLD);
}
#[test]
fn refuses_remote_docker_and_existing_unowned_resources() {
    for host in [
        "tcp://remote",
        "ssh://remote",
        "npipe:////remote/pipe/docker",
        "unix://foreign",
    ] {
        assert!(!local_context(host));
    }
    assert!(local_context("npipe:////./pipe/dockerDesktopLinuxEngine"));
    assert!(local_context("unix:///var/run/docker.sock"));
    for (field, val) in [
        ("owner", json!("other")),
        ("options", json!({"device":"/host"})),
        ("driver", json!("external")),
    ] {
        let mut f = old();
        f.volumes.get_mut(VOLUME).unwrap()[field] = val;
        assert!(action(&mut f, "update", &["--yes"]).is_err());
        assert!(
            !f.calls
                .iter()
                .any(|s| s.contains(" stop ") || s.contains(" create "))
        );
    }
    let mut f = old();
    f.services
        .insert("other".into(), instance(&id(2), OLD, "", VOLUME, ""));
    assert!(action(&mut f, "update", &["--yes"]).is_err());
}
#[test]
fn reuses_only_the_pinned_loopback_container_with_the_managed_volume() {
    let shape = installed(&old()).clone();
    assert!(owned_container(&shape.to_string()).unwrap().running);
    for (field, val) in [
        ("/image", "different"),
        ("/owner", "foreign"),
        ("/ports/8888~1tcp/0/HostIp", "0.0.0.0"),
        ("/ports/8888~1tcp/0/HostPort", "8000"),
        ("/mounts/0/Type", "bind"),
        ("/mounts/0/Name", "somewhere-else"),
        ("/mounts/0/Name", "oppi-hindsight-data-bad"),
        ("/previous", "--flag"),
        ("/id", "invalid"),
        ("/network", "host"),
    ] {
        let mut other = shape.clone();
        *other.pointer_mut(field).unwrap() = json!(val);
        assert!(owned_container(&other.to_string()).is_err());
    }
}
#[test]
fn verification_counts_never_reveal_the_bank_names() {
    let banks = Banks::from([("private bank".into(), 1)]);
    assert_eq!(update::verified_counts(&banks), "1 bank and 1 fact");
    assert_eq!(
        update::verified_counts(&Banks::new()),
        "0 banks and 0 facts"
    );
}
#[test]
fn previews_are_local_and_updates_are_repeatable_and_reversible() {
    let mut f = old();
    let preview = action(&mut f, "update", &[]).unwrap();
    assert!(preview.contains("1.3.0 → 1.3.2") && preview.contains("/memory update --yes"));
    assert!(
        f.calls
            .iter()
            .all(|l| l.contains("inspect") || l.contains(" ls "))
    );
    let out = action(&mut f, "update", &["--yes"]).unwrap();
    assert!(out.contains("2 banks") && out.contains("18 facts") && !out.contains("private bank"));
    assert_eq!(installed(&f)["image"], IMAGE);
    let next = installed(&f)["mounts"][0]["Name"].clone();
    assert_ne!(next, VOLUME);
    assert!(
        action(&mut f, "update", &["--yes"])
            .unwrap()
            .contains("already")
    );
    assert_eq!(f.volumes.len(), 2);
    assert!(
        action(&mut f, "rollback", &[])
            .unwrap()
            .contains("separate volume")
    );
    action(&mut f, "rollback", &["--yes"]).unwrap();
    assert_eq!(installed(&f), installed(&old()));
    assert_eq!(f.services[&parked(&id(2))]["mounts"][0]["Name"], next);
    assert_eq!(f.volumes.len(), 2);
    assert!(
        !f.calls
            .iter()
            .any(|s| s.starts_with("container rm") || s.starts_with("volume rm"))
    );
}
#[test]
fn failed_changes_keep_the_original_database_running() {
    for fail in [
        "image inspect",
        "volume create",
        "run --rm",
        "container create",
        "health",
        "counts",
    ] {
        let mut f = old();
        f.fail = fail;
        let err = action(&mut f, "update", &["--yes"]).unwrap_err();
        assert!(!err.contains("private bank"));
        assert_eq!(installed(&f), installed(&old()), "{fail}");
    }
}
#[test]
fn interrupted_switch_has_an_explicit_recovery_path() {
    let mut f = old();
    action(&mut f, "update", &["--yes"]).unwrap();
    let backup = f.services.remove(&parked(&id(1))).unwrap();
    f.services.insert(SWAP.into(), backup);
    assert!(
        action(&mut f, "start", &["--yes"])
            .unwrap_err()
            .contains("/memory rollback")
    );
    assert!(
        action(&mut f, "rollback", &[])
            .unwrap()
            .contains("Interrupted")
    );
    action(&mut f, "rollback", &["--yes"]).unwrap();
    assert_eq!(installed(&f), installed(&old()));
}
#[test]
fn custom_patches_require_exact_versions_and_pin_a_verified_digest() {
    for version in [
        "1.4.0",
        "1.3",
        "latest",
        "1.3.1",
        "1.3.04",
        "1.3.3/other",
        "1.3.2 --yes",
        "../",
        "--pull",
    ] {
        assert!(parse("update", &[version, "--yes"]).is_err());
    }
    let mut f = old();
    action(&mut f, "update", &["1.3.12", "--yes"]).unwrap();
    assert!(f.phases.contains(&"Downloading"));
    assert!(
        f.calls
            .iter()
            .any(|s| s == "image pull --quiet images.hindsight.ai/hindsight:1.3.12")
    );
    assert!(
        installed(&f)["image"]
            .as_str()
            .unwrap()
            .ends_with(&"a".repeat(64))
    );
    assert!(
        action(&mut f, "update", &["--yes"])
            .unwrap()
            .contains("newer")
    );
    assert!(action(&mut f, "update", &["1.3.2", "--yes"]).is_err());
    let mut f = old();
    assert!(action(&mut f, "update", &["1.3.13", "--yes"]).is_err());
    assert_eq!(installed(&f), installed(&old()));
}
