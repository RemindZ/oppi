//! Read-only, on-demand account usage. Never expose raw provider data to the session.
use super::*;

pub fn supported(id: &str, source: &AuthSource) -> bool {
    if source.is_bridge() {
        return bridge::Client::for_id(id).is_some_and(|c| c.accepts(source));
    }
    if id == "otari" {
        return source.is_saved_key()
            || source.is_environment()
            || matches!(source, AuthSource::Account(_));
    }
    if id == "kilo" {
        return matches!(source, AuthSource::Account(_));
    }
    if id == "github-copilot" {
        return source.is_saved_key()
            || matches!(source, AuthSource::Account(_) | AuthSource::Token);
    }
    source != &AuthSource::Local && endpoint(id).is_some()
}

pub(super) fn endpoint(id: &str) -> Option<String> {
    Some(
        match id {
            "litellm" => {
                let base = cloud::local_base(PiProvider::find(id)?).ok()?;
                return Some(format!("{}/key/info", base.strip_suffix("/v1")?));
            }
            "fireworks-nexus" => "https://api.fireworks.ai/verifyApiKey",
            "stencil" => "https://cloud.stencil.so/v1/usage",
            "charm-hyper" => "https://hyper.charm.land/v1/credits",
            "neuralwatt" => "https://api.neuralwatt.com/v1/quota",
            "commandcode" => "https://api.commandcode.ai/alpha/whoami",
            "cline-pass" => "https://api.cline.bot/api/v1/users/me/plan/usage-limits",
            "opencode-go" => "https://opencode.ai/inference/go/v1/usage",
            "minimax-code" => "https://api.minimax.io/backend/account/token_plan/remains_percent",
            "openrouter" => "https://openrouter.ai/api/v1/key",
            "kimi-coding" => "https://api.kimi.com/coding/v1/usages",
            "kimi-code-global" => "https://api.kimi.ai/coding/v1/usages",
            "zai" => "https://api.z.ai/api/monitor/usage/quota/limit",
            "synthetic" => "https://api.synthetic.new/v2/quotas",
            "umans" => "https://api.code.umans.ai/v1/usage",
            "venice" => "https://api.venice.ai/api/v1/api_keys/rate_limits",
            "coralbricks" => "https://inference.coralbricks.ai/v1/quota",
            _ => return None,
        }
        .into(),
    )
}

#[derive(Default)]
pub struct Allowance {
    pub five_hour_left: Option<f64>,
    pub week_left: Option<f64>,
    pub five_hour_reset: Option<u64>,
    pub week_reset: Option<u64>,
    pub details: Vec<(String, String)>,
}

pub fn fetch(
    p: PiProvider,
    source: &AuthSource,
    key_env: Option<&str>,
) -> Result<Allowance, String> {
    let id = p.id();
    validate_source(DirectModelProviderKind::Catalog(p), source)?;
    let login = LoginPin::default();
    if id == "otari" {
        let (key, route) = catalog_connection(p, source, key_env, &login)?;
        let origin =
            cloud::otari_origin(route_field(&route, "OTARI_REGION")).map_err(|e| e.message)?;
        let reply = flows::http("GET", &format!("{origin}/api/v1/key/budget"))
            .set("authorization", &format!("Bearer {key}"))
            .call();
        if matches!(reply, Err(ureq::Error::Status(403, _))) {
            return Err(
                "Usage unavailable (HTTP 403). Check whether the Otari key grants usage:read."
                    .into(),
            );
        }
        return parse(id, &read_usage(reply)?);
    }
    let url = if id == "kilo" {
        "https://ai-gateway.kilo.ai/api/v1/profile".into()
    } else {
        endpoint(id).ok_or("Usage is available on the provider dashboard.")?
    };
    let credential = |rejected: Option<&str>| {
        if id == "kilo" {
            let AuthSource::Account(name) = source else {
                return Err("Kilo balance requires an account with profile access.".into());
            };
            return account_token(id, name, "usageAccess", rejected, None, &login);
        }
        if rejected.is_some() {
            return resolve(
                DirectModelProviderKind::Catalog(p),
                source,
                rejected,
                &login,
            );
        }
        catalog_connection(p, source, key_env, &login).map(|(key, _)| key)
    };
    let key = credential(None)?;
    if key.is_empty() {
        return Err("Usage needs an authenticated connection.".into());
    }
    let get = |key: &str| {
        let auth = if id == "zai" {
            key.to_owned()
        } else {
            format!("Bearer {key}")
        };
        let mut req = flows::http("GET", &url).set("authorization", &auth);
        if id == "stencil" {
            req = req.set(
                "x-stencil-client",
                concat!("oppi/", env!("CARGO_PKG_VERSION")),
            );
        }
        req
    };
    let reply = match get(&key).call() {
        Err(ureq::Error::Status(401, _))
            if matches!(source, AuthSource::Account(_))
                && matches!(id, "kimi-coding" | "kimi-code-global" | "stencil" | "kilo") =>
        {
            get(&credential(Some(&key))?).call()
        }
        other => other,
    };
    if id == "fireworks-nexus" {
        return nexus_usage(usage_response(reply)?, &key);
    }
    let mut payload = read_usage(reply)?;
    if id == "commandcode" {
        // Credits are scoped to the key's organization. Never default an invalid org to personal billing.
        let identity = payload.get("data").unwrap_or(&payload);
        let invalid = "Command Code did not identify this key's workspace.";
        if identity["user"]["id"].as_str().is_none_or(str::is_empty) {
            return Err(invalid.into());
        }
        let mut credits =
            url::Url::parse("https://api.commandcode.ai/alpha/billing/credits").unwrap();
        if !identity["org"].is_null() {
            let org = identity["org"]["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
                .ok_or(invalid)?;
            credits.query_pairs_mut().append_pair("orgId", org);
        }
        payload = read_usage(
            flows::http("GET", credits.as_str())
                .set("authorization", &format!("Bearer {key}"))
                .call(),
        )?;
    }
    parse(id, &payload)
}

fn nexus_usage(verified: ureq::Response, key: &str) -> Result<Allowance, String> {
    let account = verified
        .header("x-fireworks-account-id")
        .unwrap_or_default();
    let account = account.strip_prefix("accounts/").unwrap_or(account);
    if account.is_empty()
        || account.len() > 128
        || !account
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        || reflects_credential(account, &[key])
    {
        return Err("Fireworks did not identify this key's account.".into());
    }
    let url = format!("https://api.fireworks.ai/v1/accounts/{account}/usageSavings:query");
    let today = time::OffsetDateTime::now_utc().date();
    let end = today.next_day().ok_or("Invalid usage window.")?;
    // SELF avoids querying the entire organization even if the user has an admin key.
    let payload = read_usage(
        flows::http("POST", &url)
            .set("authorization", &format!("Bearer {key}"))
            .send_json(json!({
                "scope":"SELF", "timeDimension":"DAY", "pageSize":1,
                "startDate":{"year":today.year(),"month":u8::from(today.month()),"day":1},
                "endDate":{"year":end.year(),"month":u8::from(end.month()),"day":end.day()}
            })),
    )?;
    parse("fireworks-nexus", &payload)
}

fn usage_response(reply: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, String> {
    match reply {
        Ok(r) if r.status() == 200 => Ok(r),
        Err(ureq::Error::Status(code, _)) => Err(format!(
            "Usage unavailable (HTTP {code}). Check the selected connection and plan."
        )),
        _ => Err("Usage unavailable. Check network access to this provider.".into()),
    }
}

fn read_usage(reply: Result<ureq::Response, ureq::Error>) -> Result<Value, String> {
    let response = usage_response(reply)?;
    serde_json::from_reader(response.into_reader().take(512 * 1024))
        .map_err(|_| "Invalid usage response.".into())
}

/// GitHub's user billing endpoint is distinct from the Copilot inference gateway.
/// Never forward a gateway credential, an installation token or an enterprise login.
pub fn copilot(source: &AuthSource) -> Result<Allowance, String> {
    let kind = DirectModelProviderKind::GitHubCopilot;
    let required =
        "GitHub AI credits require a user token with Plan read access. Check GitHub billing.";
    if let AuthSource::Account(name) = source
        && copilot_enterprise(name, None)?.is_some()
    {
        return Err("Check enterprise AI credits with your GitHub administrator. Per-turn credits appear when reported.".into());
    }
    if !supported(kind.id(), source) {
        return Err(required.into());
    }
    let login = LoginPin::default();
    let mut key = resolve(kind, source, None, &login)?;
    let get = |url: &str, key: &str| {
        flows::http("GET", url)
            .set("accept", "application/vnd.github+json")
            .set("x-github-api-version", "2026-03-10")
            .set("authorization", &format!("Bearer {key}"))
    };
    let eligible = |s: &str| s.starts_with("github_pat_") || s.starts_with("ghu_");
    if !eligible(&key) {
        return Err(required.into());
    }
    let user = "https://api.github.com/user";
    let identity = read_usage(match get(user, &key).call() {
        Err(ureq::Error::Status(401, _)) if matches!(source, AuthSource::Account(_)) => {
            key = resolve(kind, source, Some(&key), &login)?;
            if !eligible(&key) {
                return Err(required.into());
            }
            get(user, &key).call()
        }
        res => res,
    })?;
    let invalid = "GitHub returned an incomplete billing report.";
    let login = identity["login"]
        .as_str()
        .filter(|s| {
            (1..=64).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        .ok_or(invalid)?;
    let url = format!("https://api.github.com/users/{login}/settings/billing/ai_credit/usage");
    let reply = match get(&url, &key).call() {
        Err(ureq::Error::Status(403 | 404, _)) => return Err(required.into()),
        other => other,
    };
    let body = read_usage(reply)?;
    let year = body["timePeriod"]["year"]
        .as_u64()
        .filter(|y| (2025..=9999).contains(y))
        .ok_or(invalid)?;
    if !body["user"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(login))
    {
        return Err(invalid.into());
    }
    let rows = body["usageItems"].as_array().ok_or(invalid)?;
    let mut gross = 0.;
    let mut net = 0.;
    for row in rows {
        if !matches!(row["unitType"].as_str(), Some("ai-credits" | "credits")) {
            return Err(invalid.into());
        }
        gross += number(&row["grossQuantity"]).ok_or(invalid)?;
        net += number(&row["netQuantity"]).ok_or(invalid)?;
    }
    Ok(Allowance {
        details: vec![
            (
                format!("{year} · GitHub usage"),
                format!("{gross:.2} AI credits"),
            ),
            (
                format!("{year} · after discounts"),
                format!("{net:.2} AI credits"),
            ),
        ],
        ..Default::default()
    })
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && n.abs() < 1e18)
}

fn remaining(row: &Value) -> Option<f64> {
    let limit = number(&row["limit"]).filter(|n| *n > 0.)?;
    let left = number(&row["remaining"]).or_else(|| Some(limit - number(&row["used"])?))?;
    Some((100. * left / limit).clamp(0., 100.))
}

fn parse(id: &str, data: &Value) -> Result<Allowance, String> {
    let mut result = Allowance::default();
    let rows = &mut result.details;
    let add = |rows: &mut Vec<(String, String)>, label: &str, v: Option<f64>, unit: &str| {
        if let Some(value) = v {
            let text = match unit {
                "USD" => format!("${value:.4}"),
                "%" => format!("{:.0}% left", value.clamp(0., 100.)),
                _ => format!("{value} {unit}"),
            };
            rows.push((label.into(), text));
        }
    };
    let unused = |v: &Value| number(v).filter(|n| *n >= 0.).map(|n| (100. - n).max(0.));
    match id {
        "otari" => match (
            data["budgets_enforced"].as_bool(),
            data.get("remaining_usd"),
        ) {
            (Some(false), _) => rows.push(("Otari budget".into(), "Not enforced".into())),
            (Some(true), Some(Value::Null)) => {
                rows.push(("Otari budget".into(), "No shared USD cap".into()))
            }
            (Some(true), Some(amount)) => add(rows, "Otari · USD left", number(amount), "USD"),
            _ => {}
        },
        "fireworks-nexus" => {
            let cost = &data["total"]["actualTotalCost"];
            let dollars = cost["units"]
                .as_str()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v <= 1_000_000_000);
            let nanos = cost
                .get("nanos")
                .map_or(Some(0), Value::as_u64)
                .filter(|n| *n < 1_000_000_000);
            if cost["currencyCode"] == "USD"
                && let (Some(units), Some(fraction)) = (dollars, nanos)
            {
                add(
                    rows,
                    "Personal · month est.",
                    Some(units as f64 + fraction as f64 / 1e9),
                    "USD",
                );
            }
        }
        "kilo" => {
            let label = match data.get("organization") {
                Some(Value::Null) => "Kilo · personal",
                Some(Value::Object(_)) => "Kilo · organization",
                _ => return Err("Kilo did not identify this balance.".into()),
            };
            let balance = &data["balance"];
            let unit = if balance["isDepleted"] == true {
                "credits · depleted"
            } else {
                "credits"
            };
            add(rows, label, number(&balance["credits"]), unit);
        }
        "stencil" => {
            let window = |k: &str| {
                let v = &data["windows"][k];
                if v["state"] == "exhausted" {
                    Some(0.)
                } else {
                    number(&v["usedFraction"])
                        .filter(|n| *n >= 0.)
                        .map(|n| (100. - 100. * n).max(0.))
                }
            };
            result.five_hour_left = window("rolling5h");
            result.week_left = window("weekly7d");
            if data["plan"]["exempt"] == true {
                rows.push(("Stencil Cloud".into(), "Unmetered".into()));
            }
        }
        "charm-hyper" => add(
            rows,
            "Team balance",
            number(&data["balance"]),
            "Hypercredits",
        ),
        "neuralwatt" => {
            add(
                rows,
                "Free today",
                number(&data["daily_free_energy"]["kwh_remaining"]),
                "kWh left",
            );
            add(
                rows,
                "Subscription",
                number(&data["subscription"]["kwh_remaining"]),
                "kWh left",
            );
            add(
                rows,
                "API credits",
                number(&data["balance"]["credits_remaining_usd"]),
                "USD",
            );
            if data["subscription"]["in_overage"] == true {
                rows.push(("Overage".into(), "Included energy exhausted".into()));
            }
        }
        "litellm" => {
            let key = &data["info"];
            add(rows, "Key spend", number(&key["spend"]), "USD");
            add(rows, "Key budget", number(&key["max_budget"]), "USD");
        }
        "cline-pass" => {
            let data = data.get("data").unwrap_or(data);
            for row in data["limits"].as_array().into_iter().flatten().take(8) {
                let left = unused(&row["percentUsed"]);
                match row["type"].as_str() {
                    Some("five_hour") => result.five_hour_left = left,
                    Some("weekly") => result.week_left = left,
                    Some("monthly") => add(rows, "Monthly limit", left, "%"),
                    _ => {}
                }
            }
        }
        "commandcode" => {
            let data = data.get("data").unwrap_or(data);
            let credits = &data["credits"];
            let mut values = ["monthlyCredits", "purchasedCredits", "freeCredits"]
                .into_iter()
                .filter_map(|k| number(&credits[k]))
                .peekable();
            if values.peek().is_some() {
                add(rows, "Credit balance", Some(values.sum()), "credits");
            }
            let window = |name: &str| {
                let v = &data["windowLimits"][name];
                if v["exceeded"] == true {
                    return Some(0.);
                }
                let cap = number(&v["cap"]).filter(|n| *n > 0.)?;
                Some((100. - 100. * number(&v["used"])? / cap).clamp(0., 100.))
            };
            result.five_hour_left = window("fiveHour");
            result.week_left = window("weekly");
        }
        "opencode-go" => {
            let window = |k: &str| {
                let v = &data["usage"][k];
                if v["status"] == "rate-limited" {
                    Some(0.)
                } else {
                    unused(&v["percent"])
                }
            };
            result.five_hour_left = window("rolling");
            result.week_left = window("weekly");
            add(rows, "Monthly limit", window("monthly"), "%");
        }
        "minimax-code" => {
            if let Some(bucket) = data["model_remains"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["model_name"] == "general")
            {
                let left = |range: &str| match bucket[format!("current_{range}_status")].as_u64() {
                    Some(1) => {
                        let percent = bucket[format!("current_{range}_used_percent")]
                            .as_str()?
                            .strip_suffix('%')?;
                        unused(&Value::String(percent.to_owned()))
                    }
                    Some(2) => Some(0.),
                    _ => None,
                };
                result.five_hour_left = left("interval");
                result.week_left = left("weekly");
            }
        }
        "openrouter" => {
            let key = &data["data"];
            add(rows, "Key spend", number(&key["usage"]), "USD");
            add(
                rows,
                "Key limit left",
                number(&key["limit_remaining"]),
                "USD",
            );
            add(
                rows,
                "Spent this month",
                number(&key["usage_monthly"]),
                "USD",
            );
        }
        "kimi-coding" | "kimi-code-global" => {
            add(rows, "Account quota", remaining(&data["usage"]), "%");
            add(rows, "Total quota", remaining(&data["totalQuota"]), "%");
            let ratio = |k: &str| {
                number(&data["usages"][k]["used_ratio"])
                    .filter(|n| *n >= 0.)
                    .map(|n| 100. * (1. - n).max(0.))
            };
            result.five_hour_left = ratio("limit_5h");
            add(rows, "Monthly total", ratio("limit_month_total"), "%");
            add(rows, "Monthly code", ratio("limit_month_code"), "%");
            for item in data["limits"].as_array().into_iter().flatten().take(16) {
                let left = remaining(item.get("detail").unwrap_or(item));
                let window = &item["window"];
                let unit = window["timeUnit"]
                    .as_str()
                    .unwrap_or("")
                    .trim_start_matches("TIME_UNIT_");
                match (unit, number(&window["duration"])) {
                    ("MINUTE", Some(300.)) | ("HOUR", Some(5.)) => {
                        result.five_hour_left = left.or(result.five_hour_left)
                    }
                    ("DAY", Some(7.)) | ("WEEK", Some(1.)) => {
                        result.week_left = left.or(result.week_left)
                    }
                    _ => add(rows, "Other limit", left, "%"),
                }
            }
        }
        "zai" if data["success"] == true => {
            for item in data["data"]["limits"]
                .as_array()
                .into_iter()
                .flatten()
                .take(16)
            {
                let left = unused(&item["percentage"]);
                if !matches!(item["type"].as_str(), Some("TOKENS_LIMIT" | "CREDIT_LIMIT")) {
                    continue;
                }
                match (item["unit"].as_u64(), item["number"].as_u64().unwrap_or(1)) {
                    (Some(3), 5) => result.five_hour_left = left,
                    (Some(6), 1) | (Some(4), 7) => result.week_left = left,
                    (Some(5), 1) => add(rows, "Monthly limit", left, "%"),
                    _ => add(rows, "Plan limit", left, "%"),
                }
            }
        }
        "synthetic" => {
            result.week_left = number(&data["planWeeklyLimit"]["percentRemaining"])
                .filter(|v| (0.0..=100.0).contains(v));
            let sub = &data["subscription"];
            if let (Some(limit), Some(used)) = (number(&sub["limit"]), number(&sub["requests"])) {
                add(
                    rows,
                    "Requests left",
                    Some((limit - used).max(0.)),
                    "requests",
                );
            }
        }
        "umans" => {
            let usage = &data["usage"];
            add(
                rows,
                "Window left",
                number(&usage["weighted_remaining_requests"])
                    .or_else(|| number(&usage["remaining_requests"])),
                "requests",
            );
            add(
                rows,
                "Active sessions",
                number(&usage["concurrent_sessions"]),
                "sessions",
            );
        }
        "venice" => {
            let wallet = &data["data"]["balances"];
            add(rows, "USD balance", number(&wallet["USD"]), "USD");
            add(rows, "DIEM balance", number(&wallet["DIEM"]), "DIEM");
            add(
                rows,
                "Included",
                number(&wallet["BUNDLED_CREDITS"]),
                "credits",
            );
        }
        "coralbricks" if data["currency"] == "USD" => {
            add(rows, "Balance", number(&data["balance"]), "USD")
        }
        _ => {}
    }
    if rows.is_empty() && result.five_hour_left.is_none() && result.week_left.is_none() {
        return Err("The provider returned no recognized allowance. Check its dashboard.".into());
    }
    Ok(result)
}
