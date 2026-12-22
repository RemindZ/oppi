//! Fast prices describe the same work on the same model. Keep the table local:
//! opening a menu should never call a provider or change a speed setting.
use super::*;
use std::sync::LazyLock;

static RATES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../packages/pi-package/extensions/lib/fast-rates.json"
    ))
    .expect("bundled Fast rates must be valid JSON")
});

pub(super) fn pricing_url() -> &'static str {
    RATES["source"].as_str().expect("bundled pricing URL")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum BusinessOffer {
    Applies,
    PlanUnknown,
    None,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FastRates {
    included: f64,
    credits: f64,
    offer: BusinessOffer,
}

impl FastRates {
    pub(super) fn current(session: &ShellSession, provider: &ProviderConfig) -> Option<Self> {
        let config = codex_usage_provider_config(provider)?;
        if !config.supports_fast() {
            return None;
        }
        let now = current_time_ms()?;
        let usage = &session.usage_state;
        let plan = usage
            .live_limits
            .as_ref()
            .filter(|s| usage.live_error.is_none() && s.source == OPENAI_CODEX_PROVIDER_ID)
            .and_then(|s| s.plan_type.as_deref());
        Self::lookup(&config.model, plan, now)
    }

    fn lookup(id: &str, plan: Option<&str>, now: u64) -> Option<Self> {
        let included = RATES["included"].get(id)?.as_f64()?;
        let credits = RATES["creditMultiplier"].as_f64()?;
        let offer = if now >= RATES["business"]["expiresAtMs"].as_u64()? {
            BusinessOffer::None
        } else {
            match plan
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .replace('-', "_")
                .as_str()
            {
                "business" | "business_standard" | "business_premium" => BusinessOffer::Applies,
                "plus" | "pro" | "enterprise" | "edu" => BusinessOffer::None,
                _ => BusinessOffer::PlanUnknown,
            }
        };
        let (included, credits) = if offer == BusinessOffer::Applies {
            (1., 1.)
        } else {
            (included, credits)
        };
        Some(Self {
            included,
            credits,
            offer,
        })
    }

    pub(super) fn badge(self) -> String {
        format!("{}× plan · {}× credits", self.included, self.credits)
    }

    pub(super) fn comparison(self) -> String {
        let mut lines = vec![
            format!("Plan limit 1% Standard → {}% Fast", self.included),
            format!("or credits 10 Standard → {} Fast", self.credits * 10.),
        ];
        if self.offer != BusinessOffer::None {
            let through = RATES["business"]["through"].as_str().unwrap_or_default();
            lines.push(format!("Business · 1× through {through}"));
        }
        lines.push("Priority service. Speed varies.".into());
        lines.join("\n")
    }

    pub(super) fn preview(self) -> String {
        let fast = if self.offer == BusinessOffer::PlanUnknown {
            "Usually"
        } else {
            "Fast"
        };
        format!("{fast} · {}", self.badge())
    }

    pub(super) fn note(self) -> String {
        let through = RATES["business"]["through"].as_str().unwrap_or_default();
        match self.offer {
            BusinessOffer::Applies => {
                format!("ChatGPT Business matches Standard through {through}.")
            }
            BusinessOffer::PlanUnknown => format!("Business uses 1× through {through}."),
            BusinessOffer::None => String::new(),
        }
    }

    pub(super) fn example(self) -> String {
        format!(
            "If Standard uses 1% of your limit, the same work on Fast uses about {}%.\nIf you pay with credits, 10 on Standard equals {} on Fast.",
            self.included,
            self.credits * 10.
        )
    }

    pub(super) fn summary(self) -> String {
        let usually = if self.offer == BusinessOffer::PlanUnknown {
            "normally "
        } else {
            ""
        };
        let mut line = format!(
            "Fast {usually}uses {}× plan allowance or {}× credits.",
            self.included, self.credits
        );
        let note = self.note();
        if !note.is_empty() {
            line.push(' ');
            line.push_str(&note);
        }
        line
    }

    pub(super) fn json(self) -> Value {
        json!({
            "includedMultiplier":self.included, "creditMultiplier":self.credits,
            "note":self.note(), "source":pricing_url(), "checkedOn":RATES["checkedOn"],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DEC_2026: u64 = 1_796_515_200_000;
    const JAN_2027: u64 = 1_798_761_600_000;

    #[test]
    fn fast_rates_use_exact_model_ids_and_separate_plan_usage_from_credits() {
        for (id, factor) in [
            ("gpt-6.3-astra", 2.),
            ("gpt-6.2-sol", 2.),
            ("gpt-6.2-astra", 2.),
            ("gpt-6.1-sol", 2.5),
            ("gpt-6.1-terra", 2.5),
            ("gpt-6-astra", 2.5),
            ("gpt-6-sol", 2.5),
            ("gpt-6-luna", 2.5),
        ] {
            let r = FastRates::lookup(id, Some("plus"), DEC_2026).unwrap();
            assert_eq!(r.included, factor);
            assert_eq!(r.credits, 2.);
            assert!(r.example().contains(&format!("{factor}%")));
            assert!(r.note().is_empty());
        }
        assert!(FastRates::lookup("gpt-6.3-astra-next", Some("pro"), DEC_2026).is_none());
    }

    #[test]
    fn fast_rates_expire_the_business_exception_and_explain_unknown_plans() {
        let get = |plan, time| FastRates::lookup("gpt-6.3-astra", plan, time).unwrap();
        for plan in ["Business", "business-standard", "business_premium"] {
            let current = get(Some(plan), JAN_2027 - 1);
            assert_eq!(current.badge(), "1× plan · 1× credits");
            assert!(current.note().contains("31 Dec 2026"));
            let after = get(Some(plan), JAN_2027);
            assert_eq!(after.badge(), "2× plan · 2× credits");
            assert!(after.note().is_empty());
        }
        for plan in [None, Some("other"), Some("not-business")] {
            let r = get(plan, DEC_2026);
            assert_eq!(r.included, 2.);
            assert!(r.summary().contains("normally"));
            assert!(r.note().contains("Business"));
        }
    }
}
