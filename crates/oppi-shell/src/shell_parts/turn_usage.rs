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
    subscription: bool,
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
        self.subscription |= provider == Some("openai-codex");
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
        let mut parts = Vec::new();
        if self.missing == self.calls {
            parts.push("tokens unavailable".into());
        } else if self.missing > 0 {
            parts.push(format!("{} tokens (partial)", self.total));
        } else {
            parts.push(format!("{} tokens", self.total));
            if !self.no_split {
                parts.push(format!("↑{} ↓{}", self.input, self.output));
            }
        }
        if self.cached > 0 {
            parts.push(format!("{} cached", self.cached));
        }
        if self.subscription {
            parts.push("ChatGPT plan".into());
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
                format!("{prefix}{label} AI credits ({amount} equiv.)")
            } else {
                format!("{prefix}{amount}")
            });
        }
        if self.calls > 1 {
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
