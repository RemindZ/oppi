//! Disposable GitLab CLI peer for the provider wire tests. No network or real credentials.
use std::{env, fs, io::Read};

fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let root = env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let mode = fs::read_to_string(root.join("glab-mode")).unwrap();
    assert!(mode.starts_with("oppi-fixture-"));
    for key in [
        "GITLAB_TOKEN",
        "GITLAB_ACCESS_TOKEN",
        "OAUTH_TOKEN",
        "CI_JOB_TOKEN",
        "GLAB_DEBUG_TOKEN",
    ] {
        assert!(env::var_os(key).is_none());
    }
    for (name, expected) in [
        ("GITLAB_HOST", "gitlab.com"),
        ("GITLAB_API_HOST", "gitlab.com"),
        ("GLAB_API_PROTOCOL", "https"),
        ("GLAB_SKIP_TLS_VERIFY", "false"),
        ("GLAB_DEBUG", "false"),
        ("GLAB_SEND_TELEMETRY", "false"),
    ] {
        assert_eq!(env::var(name).unwrap(), expected);
    }
    if args == ["config", "get", "use_keyring", "--host", "gitlab.com"] {
        match mode.as_str() {
            "oppi-fixture-plaintext" => println!("false"),
            "oppi-fixture-signed-out" => (),
            _ => println!("true"),
        }
    } else if args == ["api", "user", "--hostname", "gitlab.com"] {
        println!(
            "{}",
            r#"{"state":"active","id":9,"username":"secret-identity"}"#
        );
    } else if args == ["auth", "login", "--help"] {
        println!("--insecure-storage");
    } else if args
        == [
            "auth",
            "login",
            "--hostname",
            "gitlab.com",
            "--web",
            "--api-host",
            "gitlab.com",
            "--api-protocol",
            "https",
            "--insecure-storage=false",
        ]
    {
        assert_eq!(env::var("GLAB_USE_KEYRING").unwrap(), "true");
        fs::write(root.join("glab-mode"), "oppi-fixture-login").unwrap();
    } else {
        assert_eq!(
            args,
            [
                "api",
                "ai/third_party_agents/direct_access",
                "--hostname",
                "gitlab.com",
                "--method",
                "POST",
                "--input",
                "-",
                "--header",
                "Content-Type: application/json"
            ]
        );
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf).unwrap();
        assert_eq!(buf, r#"{"feature_flags":{"DuoAgentPlatformNext":true}}"#);
        let path = root.join("grant-count");
        let index = fs::read_to_string(&path)
            .unwrap_or_default()
            .parse::<usize>()
            .unwrap_or_default()
            + 1;
        fs::write(&path, index.to_string()).unwrap();
        if mode == "oppi-fixture-rejected" {
            println!("secret-grant-error");
            std::process::exit(1);
        }
        if mode == "oppi-fixture-corrupt" {
            println!(
                "{}",
                r#"{"token":"never-forward","headers":{"X-Gitlab-Id":"bad\r\nheader"}}"#
            );
            return;
        }
        println!("{}", r#"{"token":"glab-grant-@","headers":{"X-Gitlab-Global-User-Id":"user","Host":"bad","Authorization":"bad"}}"#.replace('@',&index.to_string()));
    }
}
