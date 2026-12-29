//! One receipt per user turn. A tool loop has several provider requests.
use super::*;

#[derive(Clone, Debug, Default)]
pub(super) struct TurnUsage {
    total: i64,
    input: i64,
    output: i64,
    cached: i64,
    calls: usize,
    missing: usize,
    no_split: bool,
    usd: f64,
    estimated: bool,
    unpriced: bool,
    plan: Option<&'static str>,
    copilot: bool,
}

impl TurnUsage {
    pub(super) fn observe(&mut self, d: &Diagnostic) {
        let n = |key| diagnostic_i64(d, key).filter(|n| *n >= 0);
        let input = n("inputTokens");
        let output = n("outputTokens");
        let total = n("totalTokens").or_else(|| Some(input?.saturating_add(output?)));
        self.calls += 1;
        if total.is_none() {
            self.missing += 1;
        }
        self.no_split |= input.is_none() || output.is_none();
        self.total = self.total.saturating_add(total.unwrap_or_default());
        self.input = self.input.saturating_add(input.unwrap_or_default());
        self.output = self.output.saturating_add(output.unwrap_or_default());
        self.cached = self
            .cached
            .saturating_add(n("cachedTokens").unwrap_or_default());
        let provider = d.metadata.get("provider").map(String::as_str);
        let account = d
            .metadata
            .get("billing")
            .is_some_and(|value| value == "subscription");
        self.plan = provider
            .and_then(|id| {
                d.metadata
                    .get("authSource")
                    .and_then(|source| AuthSource::parse(source).ok())
                    .map_or_else(
                        || oppi_protocol::billing_plan(id, account),
                        |source| source.plan(id),
                    )
            })
            .or(self.plan);
        self.copilot |= provider == Some("github-copilot");
        let usd = |key: &str| {
            d.metadata
                .get(key)?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.)
        };
        if let Some(nano) = diagnostic_u64(d, "copilotNanoAiu") {
            self.usd += nano as f64 / 1e11;
        } else if let Some(cost) = usd("costUsd") {
            self.usd += cost;
        } else if let Some(cost) = usd("estimatedCostUsd") {
            self.usd += cost;
            self.estimated = true;
        } else {
            self.unpriced = true;
        }
    }

    pub(super) fn line(&self) -> String {
        self.format(false)
    }

    pub(super) fn summary(&self) -> String {
        self.format(true)
    }

    fn format(&self, compact: bool) -> String {
        let mut parts = Vec::new();
        if self.missing == self.calls {
            parts.push("tokens unavailable".into());
        } else if self.missing > 0 {
            parts.push(format!("{} tokens (partial)", self.total));
        } else {
            parts.push(format!("{} tokens", self.total));
            if !compact && !self.no_split {
                parts.push(format!("↑{} ↓{}", self.input, self.output));
            }
        }
        if compact && self.calls > 1 {
            parts.push(format!("{} calls", self.calls));
        }
        if !compact && self.cached > 0 {
            parts.push(format!("{} cached", self.cached));
        }
        if let Some(plan) = self.plan.filter(|_| !self.copilot || self.unpriced) {
            parts.push(plan.into());
        } else if self.unpriced || !self.usd.is_finite() {
            parts.push("cost unavailable".into());
        } else {
            let prefix = if self.estimated { "est. " } else { "" };
            let amount = if self.usd > 0. && self.usd < 0.0001 {
                "<$0.0001".into()
            } else {
                format!("${:.4}", self.usd)
            };
            parts.push(if self.copilot {
                let credits = self.usd * 100.;
                let label = if credits > 0. && credits < 0.01 {
                    "<0.01".into()
                } else {
                    format!("{credits:.2}")
                };
                if compact {
                    format!("{prefix}{label} AI credits")
                } else {
                    format!("{prefix}{label} AI credits ({amount} equiv.)")
                }
            } else {
                format!("{prefix}{amount}")
            });
        }
        if !compact && self.calls > 1 {
            parts.push(format!("{} calls", self.calls));
        }
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn report(provider: &str, fields: &[(&str, &str)]) -> Diagnostic {
        let mut metadata = BTreeMap::from([("provider".into(), provider.into())]);
        metadata.extend(fields.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        Diagnostic {
            level: oppi_protocol::DiagnosticLevel::Info,
            message: String::new(),
            metadata,
        }
    }
    #[test]
    fn copilot_bridge_shows_only_reported_credits() {
        let mut receipt = TurnUsage::default();
        receipt.observe(&report(
            "github-copilot",
            &[
                ("authSource", "bridge"),
                ("totalTokens", "17"),
                ("copilotNanoAiu", "2500000000"),
            ],
        ));
        assert!(receipt.line().contains("2.50 AI credits ($0.0250 equiv.)"));
        assert_eq!(receipt.summary(), "17 tokens · 2.50 AI credits");
        receipt.observe(&report(
            "github-copilot",
            &[("authSource", "bridge"), ("totalTokens", "6")],
        ));
        assert!(receipt.line().contains("Copilot plan"));
        assert!(!receipt.line().contains("equiv."));
    }

    #[test]
    fn claude_windows_survive_tool_steps_without_new_quota_events() {
        let mut usage = NativeUsageState::default();
        for (key, pct) in [
            ("planFiveHourRemaining", "79"),
            ("planWeekRemaining", "42"),
            ("totalTokens", "38"),
        ] {
            usage.observe_provider_diagnostic(
                "t",
                &report(
                    "anthropic",
                    &[
                        ("component", "provider"),
                        ("billing", "subscription"),
                        ("authSource", "bridge:work"),
                        (key, pct),
                        ("planWeekResetsAt", "1893456000"),
                    ],
                ),
            );
        }
        assert_eq!(usage.session_footer_label(), "usage 5h 79% left");
        assert_eq!(
            usage.weekly_footer_label().as_deref(),
            Some("week 42% left")
        );
        assert!(usage.panel_limits_line().contains("week 42% left reset="));
    }

    #[test]
    fn claude_receipts_use_the_selected_billing_source() {
        for (source, expected) in [
            ("bridge", "Claude.ai plan"),
            ("bridge:work", "Claude.ai plan"),
            ("account:work", "est. $0.0040"),
        ] {
            let mut receipt = TurnUsage::default();
            receipt.observe(&report(
                "anthropic",
                &[
                    ("authSource", source),
                    ("totalTokens", "38"),
                    ("estimatedCostUsd", "0.004"),
                ],
            ));
            assert_eq!(receipt.line(), format!("38 tokens · {expected}"));
            assert_eq!(receipt.summary(), receipt.line());
        }
    }

    #[test]
    fn receipts_keep_plans_separate_from_api_estimates() {
        for id in ["openai", "xai", "qwen-portal"] {
            let mut plan = TurnUsage::default();
            plan.observe(&report(
                id,
                &[("billing", "subscription"), ("totalTokens", "100")],
            ));
            assert!(!plan.line().contains("cost unavailable"));
            let mut api = TurnUsage::default();
            api.observe(&report(
                id,
                &[("estimatedCostUsd", "0.001"), ("totalTokens", "100")],
            ));
            assert!(api.line().contains("est. $0.0010"));
        }
        for id in [
            "kimi-coding",
            "kimi-code-global",
            "opencode-go",
            "alibaba-token-plan",
            "zhipu-coding-plan",
            "minimax-code",
            "coralbricks-subscription",
            "stepfun-plan",
            "stepfun-plan-cn",
        ] {
            let mut receipt = TurnUsage::default();
            receipt.observe(&report(
                id,
                &[
                    ("authSource", "saved-key"),
                    ("estimatedCostUsd", "1"),
                    ("totalTokens", "100"),
                ],
            ));
            assert!(
                receipt.line().contains("100 tokens") && !receipt.line().contains('$'),
                "{id}"
            );
        }
    }

    #[test]
    fn breakdown_separates_same_model_by_billing_source() {
        let mut usage = NativeUsageState::default();
        for (src, tag) in [
            ("account:work", "subscription"),
            ("saved-key", "api"),
            ("saved-key", "api"),
        ] {
            usage.observe_provider_diagnostic(
                "t",
                &report(
                    "openai",
                    &[
                        ("component", "provider"),
                        ("authSource", src),
                        ("model", "demo"),
                        ("billing", tag),
                        ("totalTokens", "20"),
                        ("estimatedCostUsd", "0.001"),
                    ],
                ),
            );
        }
        assert_eq!(usage.by_model.len(), 2);
        let receipt =
            |source: &str| usage.by_model[&("openai".into(), source.into(), "demo".into())].line();
        assert_eq!(receipt("account:work"), "20 tokens · ChatGPT plan");
        assert_eq!(receipt("saved-key"), "40 tokens · est. $0.0020 · 2 calls");
        assert_eq!(
            usage.by_model[&("openai".into(), "saved-key".into(), "demo".into())].summary(),
            "40 tokens · 2 calls · est. $0.0020"
        );
        assert_eq!(usage.session.total_tokens, 60);
    }

    #[test]
    fn copilot_counts_tool_calls_and_distinguishes_zero_from_unknown() {
        let mut turn = TurnUsage::default();
        turn.observe(&report(
            "github-copilot",
            &[
                ("inputTokens", "120"),
                ("outputTokens", "10"),
                ("cachedTokens", "90"),
                ("copilotNanoAiu", "0"),
            ],
        ));
        assert!(turn.line().contains("0.00 AI credits"));
        turn.observe(&report(
            "github-copilot",
            &[
                ("inputTokens", "180"),
                ("outputTokens", "40"),
                ("copilotNanoAiu", "2450000000"),
            ],
        ));
        assert_eq!(
            turn.line(),
            "350 tokens · ↑300 ↓50 · 90 cached · 2.45 AI credits ($0.0245 equiv.) · 2 calls"
        );
        turn.observe(&report("github-copilot", &[]));
        assert_eq!(
            turn.line(),
            "350 tokens (partial) · 90 cached · cost unavailable · 3 calls"
        );
    }
}
