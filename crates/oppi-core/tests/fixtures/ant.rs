//! Offline stand-in for the official ant credential owner. No networking or model calls.
use std::{env, fs, path::PathBuf};
fn main() {
    let dir = PathBuf::from(env::var_os("ANTHROPIC_CONFIG_DIR").unwrap());
    assert_eq!(dir.file_name().unwrap(), "oppi");
    assert!(dir.parent().unwrap().join("oppi-fixture-only").is_file());
    for name in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "OPPI_ANTHROPIC_CLI",
        "GITHUB_TOKEN",
    ] {
        assert!(env::var_os(name).is_none());
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let manual = args == ["auth", "login", "--profile", "travel", "--no-browser"];
    let profile = if manual { "travel" } else { "studio" };
    let token = if manual || args == ["auth", "login", "--profile", "studio"] {
        if manual {
            eprintln!("Do not display this diagnostic - NEVER-SEEN");
            eprintln!(
                "https://platform.claude.com/oauth/authorize?client_id=test-local&code_challenge=xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx&code_challenge_method=S256&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback%3Fapp%3Danthropic-cli&response_type=code&scope=user%3Aprofile+user%3Ainference+user%3Adeveloper&state=sssssssssssssssssssssssssssssssssssssssssss"
            );
            eprint!("Paste your code here: ");
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            assert!(matches!(
                line.trim(),
                "fixture-code-NEVER-SEEN"
                    | "fixture-code-NEVER-SEEN#sssssssssssssssssssssssssssssssssssssssssss"
            ));
        }
        fs::create_dir_all(dir.join("configs")).unwrap();
        fs::write(dir.join("active_config"), profile).unwrap();
        fs::create_dir_all(dir.join("credentials")).unwrap();
        fs::write(dir.join(format!("configs/{profile}.json")),r#"{"version":"1.0","organization_id":"org1","workspace_id":"wrkspc_1","authentication":{"type":"user_oauth","client_id":"test-local","console_url":"https://platform.claude.com"}} "#).unwrap();
        "initial"
    } else {
        assert_eq!(
            args,
            [
                "auth",
                "print-credentials",
                "--profile",
                "studio",
                "--access-token"
            ]
        );
        use std::io::Write;
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(dir.join("refresh-count"))
            .unwrap()
            .write_all(b"1")
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(70));
        "rotated"
    };
    fs::write(dir.join(format!("credentials/{profile}.json")),format!(r#"{{"access_token":"sk-ant-oat01-{token}","type":"oauth_token","scope":"user:profile user:inference user:developer","organization_uuid":"org1","workspace_id":"wrkspc_1","refresh_token":"owner-refresh","expires_at":4102444800}}"#)).unwrap();
    println!("This output must stay private");
}
