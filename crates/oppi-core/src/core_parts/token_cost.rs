//! Price each request while its provider and cache counters are known. Persist
//! only the result in diagnostics so resuming a thread never reprices old turns.
use super::*;
use std::sync::LazyLock;

static RATES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../packages/pi-package/extensions/lib/token-rates.json"
    ))
    .expect("bundled token prices")
});

fn configured_rate(
    endpoint: &str,
    model: &str,
    providers: &serde_json::Map<String, Value>,
) -> Option<Value> {
    let mut matched = None;
    for provider in providers.values() {
        for entry in provider["models"].as_array().into_iter().flatten() {
            if entry["id"] != model {
                continue;
            }
            let base = entry["baseUrl"]
                .as_str()
                .or_else(|| provider["baseUrl"].as_str())
                .unwrap_or_default();
            if base
                .trim_end_matches('/')
                .trim_end_matches("/chat/completions")
                != endpoint.trim_end_matches("/chat/completions")
            {
                continue;
            }
            // Multiple aliases for one route can have different contracts.
            if matched.is_some() {
                return None;
            }
            let cost = &entry["cost"];
            matched = Some(json!([
                cost["input"],
                cost["cacheRead"],
                cost["cacheWrite"],
                cost["output"]
            ]));
        }
    }
    matched
}

fn estimate(rate: &Value, usage: ProviderTokenUsage) -> Option<f64> {
    let input = usage.input_tokens?;
    let read = usage.cached.unwrap_or(0);
    let write = usage.written.unwrap_or(0);
    let fresh = input.checked_sub(read)?.checked_sub(write)?;
    if fresh < 0 {
        return None;
    }
    let offset = if rate[4].as_i64().is_some_and(|threshold| input > threshold) {
        5
    } else {
        0
    };
    let mut total = 0.;
    for (i, tokens) in [fresh, read, write, usage.output_tokens?]
        .into_iter()
        .enumerate()
    {
        if tokens > 0 {
            total += rate[offset + i].as_f64().filter(|n| *n >= 0.)? * tokens as f64;
        }
    }
    total.is_finite().then_some(total / 1_000_000.)
}

pub(super) fn record(
    metadata: &mut BTreeMap<String, String>,
    config: &DirectModelProviderConfig,
    endpoint: &str,
    usage: ProviderTokenUsage,
) {
    use DirectModelProviderKind::*;
    let provider = match config.kind {
        OpenAiCodex => return,
        GitHubCopilot => {
            if let Some(nano) = usage.nano_aiu {
                metadata.insert("copilotNanoAiu".into(), nano.to_string());
                return;
            }
            "github-copilot"
        }
        OpenAiCompatible => {
            if let Some(usd) = usage.cost_usd {
                metadata.insert("costUsd".into(), usd.to_string());
                return;
            }
            match metadata["endpoint"].as_str() {
                "https://api.openai.com" => "openai",
                "https://api.anthropic.com" => "anthropic",
                "https://generativelanguage.googleapis.com" => "google",
                _ => "custom",
            }
        }
    };
    let custom;
    let rate = if provider == "custom" {
        let (Some(providers), _) =
            model_registry_providers_from_path(&model_registry_models_json_path())
        else {
            return;
        };
        let Some(rate) = configured_rate(endpoint, &config.model, &providers) else {
            return;
        };
        custom = rate;
        &custom
    } else {
        &RATES[provider][&config.model]
    };
    if let Some(usd) = estimate(rate, usage) {
        metadata.insert("estimatedCostUsd".into(), usd.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reported_money_requires_a_currency() {
        let parse = |u| provider_usage(&json!({"usage":u}), None);
        assert!(parse(json!({"cost":12})).is_none());
        for key in ["costUsd", "cost_usd"] {
            assert_eq!(parse(json!({(key):0})).unwrap().cost_usd, Some(0.));
        }
    }
    #[test]
    fn rates_charge_cache_once_and_use_the_correct_request_tier() {
        let rate = &RATES["github-copilot"]["claude-haiku-5.5"];
        let mut usage = ProviderTokenUsage {
            input_tokens: Some(100_000),
            output_tokens: Some(2000),
            cached: Some(50_000),
            written: Some(10_000),
            ..Default::default()
        };
        assert_eq!(estimate(rate, usage), Some(0.00675));
        usage.input_tokens = Some(100_001);
        assert_eq!(estimate(rate, usage), Some(0.0337505));
        assert_eq!(estimate(&RATES["openai"]["claude-haiku-5.5"], usage), None);
        usage.input_tokens = Some(12);
        assert_eq!(estimate(rate, usage), None);
    }

    #[test]
    fn configured_prices_require_the_same_model_and_endpoint() {
        let providers = json!({"proxy":{"baseUrl":"https://private.example/v1","models":[{"id":"gpt-6-luna","cost":{"input":2,"output":6}}]}});
        let find = |url| configured_rate(url, "gpt-6-luna", providers.as_object().unwrap());
        assert_eq!(find("https://other.example/v1/chat/completions"), None);
        let price = find("https://private.example/v1/chat/completions").unwrap();
        let usage = ProviderTokenUsage {
            input_tokens: Some(1000),
            output_tokens: Some(1000),
            ..Default::default()
        };
        assert_eq!(estimate(&price, usage), Some(0.008));
        assert_eq!(
            estimate(
                &price,
                ProviderTokenUsage {
                    cached: Some(500),
                    ..usage
                }
            ),
            None
        );
    }
}
