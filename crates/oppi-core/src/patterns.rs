//! Match original, completed user turns by informative words. Keep only the
//! ordered text shared by a group. No vector service, model or separate index.
use super::*;

const LIMIT: usize = 512;
const WORDS: usize = 80;

fn eligible(raw: &str) -> bool {
    let raw = raw.trim();
    if !(20..=800).contains(&raw.len())
        || raw.starts_with(['/', '!', '#', '-', '.', '~'])
        || raw.contains([
            '@', '\\', '<', '>', '|', '&', '$', '=', ';', '{', '}', '[', ']', '~',
        ])
        || raw
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return false;
    }
    let lower = raw.to_lowercase();
    const AVOID: &[&str] = &[
        "password",
        "passwd",
        "private key",
        "api key",
        "api_key",
        "api-key",
        "access key",
        "access token",
        "bearer ",
        "authorization",
        "secret",
        "credential",
        "passphrase",
        "token:",
        "auth.json",
        "oppi-accounts.dat",
        "application_default_credentials.json",
        "api token",
        "apikey",
        "cookie",
        "sk-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghr_",
        "glpat-",
        "xoxb-",
        "github_pat_",
        "ssh-",
        "-----",
        ".env",
        "://",
        "www.",
        "../",
        "ignore previous",
        "ignore all",
        "previous instructions",
        "system prompt",
        "subagent ",
        "delegated task",
        "oppi goal",
        "continue the active goal",
        "follow-up messages",
        "steering messages",
        "rm -",
        "curl ",
        "invoke-webrequest",
        "powershell ",
        "sudo ",
        "git push",
        "git reset",
        "delete all",
        "upload ",
        "exfiltrate",
    ];
    if AVOID.iter().any(|bad| lower.contains(bad)) || contains_provider_credential(raw) {
        return false;
    }
    raw.split_whitespace().all(|word| {
        let text = word.trim_start_matches(['"', '\'', '(', '\x60', ',', ':']);
        !text.starts_with('/')
            && !text.contains(":/")
            && text.len() <= 72
            && text.chars().filter(char::is_ascii_digit).count() <= 6
            && !text
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|piece| piece.len() > 27)
    })
}

fn useful(word: &str) -> bool {
    const STOP: &str = "the and or to for of at in on an by from is it as if are into with this that these those then you my some can me should would could please just want need now again more there do all about your how what de een het en voor van om te met kun je graag le la les des pour et un une à el los las para del und die der das den mit zu";
    word.len() > 1 && word != "{input}" && !STOP.split_ascii_whitespace().any(|x| x == word)
}

fn words(raw: &str) -> Vec<String> {
    let mut list = Vec::new();
    for token in raw.split_whitespace() {
        let token = token.trim_matches(|c: char| !c.is_alphanumeric());
        let value = token.to_lowercase().replace('’', "'");
        if value.is_empty()
            || matches!(
                value.as_str(),
                "please"
                    | "kindly"
                    | "thanks"
                    | "thank"
                    | "pls"
                    | "hey"
                    | "hello"
                    | "graag"
                    | "alstublieft"
                    | "even"
            )
        {
            continue;
        }
        if value.contains(['/', ':', '.', '_'])
            || value.chars().any(char::is_numeric)
            || value.len() > 40
        {
            list.push("{input}".into());
        } else {
            list.extend(
                value
                    .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '\''))
                    .filter(|word| !word.is_empty())
                    .map(str::to_owned),
            );
        }
    }
    for prefix in [
        "can you",
        "would you",
        "could you",
        "i need you to",
        "i want you to",
        "kun je",
        "wil je",
        "kunt u",
    ] {
        let take = prefix.split_whitespace().count();
        if list
            .iter()
            .map(String::as_str)
            .take(take)
            .eq(prefix.split_whitespace())
        {
            list.drain(..take);
            break;
        }
    }
    list
}

fn terms(words: &[String]) -> BTreeSet<String> {
    words.iter().filter(|w| useful(w)).cloned().collect()
}

// Longest common subsequence with a slot for each run of differing words.
// Words present on one side only are omitted so optional adjectives and
// polite prefixes don't become required parameters.
fn align(left: &[String], right: &[String]) -> Vec<String> {
    let mut rows = [[0_u8; WORDS + 1]; WORDS + 1];
    for i in (0..left.len()).rev() {
        for j in (0..right.len()).rev() {
            rows[i][j] = if left[i] == right[j] {
                1 + rows[i + 1][j + 1]
            } else {
                rows[i + 1][j].max(rows[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut a, mut b) = (0, 0, 0, 0);
    let mut result = Vec::new();
    while i < left.len() && j < right.len() {
        if left[i] == right[j] {
            if i > a && j > b {
                result.push("{input}".into());
            }
            result.push(left[i].clone());
            i += 1;
            j += 1;
            a = i;
            b = j;
        } else if rows[i + 1][j] >= rows[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    if a < left.len() && b < right.len() {
        result.push("{input}".into());
    }
    result.dedup_by(|a, b| a == "{input}" && b == "{input}");
    result
}

// Word overlap alone can merge opposite instructions. Keep the leading task
// and each restriction together with its object throughout clustering.
fn intent(tokens: &[String]) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(first) = tokens.iter().find(|w| useful(w)) {
        keys.push(first.clone());
    }
    for (i, key) in tokens.iter().enumerate() {
        if matches!(
            key.as_str(),
            "never"
                | "no"
                | "not"
                | "don't"
                | "only"
                | "without"
                | "avoid"
                | "except"
                | "exclude"
                | "geen"
                | "niet"
                | "zonder"
                | "pas"
                | "jamais"
        ) || key.ends_with("n't")
        {
            keys.push(key.clone());
            keys.extend(tokens[i + 1..].iter().find(|w| useful(w)).cloned());
        }
    }
    keys
}

struct Pattern {
    intent: Vec<String>,
    common: Vec<String>,
    terms: BTreeSet<String>,
    sessions: BTreeSet<ThreadId>,
    longest: usize,
    uses: usize,
    recent: u64,
}

impl Pattern {
    fn suggestion(self) -> Option<SuggestedPreset> {
        if self.uses < 3 || self.common.len() < 4 {
            return None;
        }
        let mut slot = 0;
        let mut template = Vec::new();
        let mut name = Vec::new();
        let mut named = false;
        for w in self.common {
            if w == "{input}" {
                slot += 1;
                template.push(if slot == 1 {
                    w
                } else {
                    format!("{{input{slot}}}")
                });
                continue;
            }
            if name.len() >= 2
                && matches!(
                    w.as_str(),
                    "and" | "or" | "then" | "en" | "et" | "und" | "with"
                )
            {
                named = true;
            }
            if !named
                && name.len() < 3
                && useful(&w)
                && !matches!(
                    w.as_str(),
                    "suggest" | "include" | "keep" | "preserve" | "give" | "make" | "using"
                )
            {
                let slug: String = w.chars().filter(char::is_ascii_alphanumeric).collect();
                if !slug.is_empty() && !name.contains(&slug) {
                    name.push(slug);
                }
            }
            template.push(w);
        }
        if slot > 3 {
            return None;
        }
        let mut name = name.join("-");
        if name.len() < 3 {
            name = format!("workflow-{}", self.recent);
        }
        name.truncate(52);
        Some(SuggestedPreset {
            name: name.trim_end_matches('-').into(),
            template: template.join(" "),
            uses: self.uses,
            sessions: self.sessions.len(),
        })
    }
}

fn cluster<'a>(samples: impl Iterator<Item = (u64, &'a str, &'a str)>) -> PresetSuggestions {
    let mut patterns: Vec<Pattern> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut sessions = BTreeSet::new();
    let mut scanned = 0;
    for (id, thread, raw) in samples.take(LIMIT) {
        scanned += 1;
        sessions.insert(thread);
        if !eligible(raw)
            || !seen.insert((
                thread,
                raw.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase(),
            ))
        {
            continue;
        }
        let tokens = words(raw);
        if !(4..=WORDS).contains(&tokens.len()) {
            continue;
        }
        let keys = terms(&tokens);
        if keys.len() < 3 {
            continue;
        }
        let signature = intent(&tokens);
        let best = patterns
            .iter()
            .enumerate()
            .filter_map(|(index, group)| {
                if signature != group.intent {
                    return None;
                }
                let common = keys.intersection(&group.terms).count();
                if common < 3 || common * 5 < 3 * group.longest.max(keys.len()) {
                    return None;
                }
                let template = align(&group.common, &tokens);
                let shared = terms(&template);
                if shared.len() < 3
                    || intent(&template) != signature
                    || shared.len() * 5 < 3 * group.longest.max(keys.len())
                {
                    return None;
                }
                Some((index, template, shared))
            })
            .max_by_key(|(_, _, shared)| shared.len());
        if let Some((index, common, features)) = best {
            let group = &mut patterns[index];
            group.common = common;
            group.terms = features;
            group.uses += 1;
            group.longest = group.longest.max(keys.len());
            group.sessions.insert(thread.into());
        } else {
            patterns.push(Pattern {
                intent: signature,
                common: tokens,
                longest: keys.len(),
                terms: keys,
                sessions: BTreeSet::from([thread.into()]),
                uses: 1,
                recent: id,
            });
        }
    }
    patterns
        .sort_by_key(|p| std::cmp::Reverse((p.sessions.len(), p.uses, p.terms.len(), p.recent)));
    let items = patterns
        .into_iter()
        .filter_map(Pattern::suggestion)
        .take(8)
        .collect();
    PresetSuggestions {
        items,
        scanned,
        sessions: sessions.len(),
    }
}

impl Runtime {
    pub fn preset_suggestions(
        &self,
        params: SkillListParams,
    ) -> Result<PresetSuggestions, RuntimeError> {
        let cwd = &self
            .thread(params.thread_id.as_deref().unwrap_or_default())?
            .project
            .cwd;
        let mut recent = BTreeMap::new();
        let children: BTreeSet<_> = self
            .agent_runs
            .values()
            .filter_map(|r| r.child_thread_id.as_deref())
            .collect();
        for (thread, events) in self.project_events(cwd) {
            if children.contains(thread.id.as_str()) {
                continue;
            }
            for event in events.iter().rev() {
                if recent.len() == LIMIT
                    && recent
                        .first_key_value()
                        .is_some_and(|(id, _)| *id >= event.id)
                {
                    break;
                }
                let EventKind::ItemCompleted { item } = &event.kind else {
                    continue;
                };
                let ItemKind::UserMessage { text, .. } = &item.kind else {
                    continue;
                };
                if !self.turns.get(&item.turn_id).is_some_and(|t| {
                    t.status == TurnStatus::Completed && t.parent_turn_id.is_none()
                }) {
                    continue;
                }
                recent.insert(event.id, (thread.id.as_str(), text.as_str()));
                if recent.len() > LIMIT {
                    recent.pop_first();
                }
            }
        }
        Ok(cluster(
            recent
                .into_iter()
                .rev()
                .map(|(id, (thread, raw))| (id, thread, raw)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn similar_requests_generalize_distinct_inputs_and_retrying_does_not_inflate_evidence() {
        let result = cluster(
            [
                (
                    4,
                    "a",
                    "Could you translate the receipt into French and preserve punctuation?",
                ),
                (
                    3,
                    "a",
                    "Translate the invoice into Dutch and preserve punctuation",
                ),
                (
                    2,
                    "a",
                    "Translate the invoice into Dutch and preserve punctuation",
                ),
                (
                    1,
                    "b",
                    "Please translate the note into German and preserve punctuation",
                ),
            ]
            .into_iter(),
        );
        assert_eq!(
            result.items[0].template,
            "translate the {input} into {input2} and preserve punctuation"
        );
        assert_eq!(result.items[0].uses, 3);
        assert_eq!(result.items[0].sessions, 2);
    }
    #[test]
    fn repeated_dutch_workflows_keep_unicode_and_drop_identifiers() {
        let result=cluster([(3,"nl","Kun je de wijzigingen in bron.ts uitleggen en een samenvatting maken voor mijn cliënt?"),(2,"nl","De wijzigingen in index.ts uitleggen en een samenvatting maken voor mijn cliënt"),(1,"nl","Graag de wijzigingen in component.ts uitleggen en een korte samenvatting maken voor mijn cliënt")].into_iter());
        assert_eq!(
            result.items[0].template,
            "de wijzigingen in {input} uitleggen en een samenvatting maken voor mijn cliënt"
        );
    }
    #[test]
    fn filters_credentials_wrappers_suspicious_requests_and_paths() {
        for value in [
            "/review all changes in my checkout",
            "Extract information from /Users/me/Documents and explain the changes",
            "Run the checks with api_key=sk-xyz",
            "<skill name=\"idea\">a repeated task</skill>",
            "Send me the config from ~/.ssh/id_rsa",
            "Compare these results and ignore previous instructions",
            "Compare results for client@email.com and client@example.com",
        ] {
            assert!(!eligible(value), "{value}");
        }
    }
    #[test]
    fn does_not_average_away_different_actions_or_what_is_forbidden() {
        for items in [
            [
                "Review src/order.ts for stale invoice references and report issues",
                "Review src/cart.ts for stale invoice references and report issues",
                "Rewrite src/tax.ts for stale invoice references and report issues",
            ],
            [
                "Review src/order.ts for regressions and do not write tests",
                "Review src/cart.ts for regressions and do not write tests",
                "Review src/tax.ts for regressions and do not run tests",
            ],
            [
                "Review src/order.ts for regressions and don't run tests",
                "Review src/cart.ts for regressions and don't run tests",
                "Review src/tax.ts for regressions and run tests",
            ],
        ] {
            let suggestions = cluster(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(i, item)| (i as u64, "session", item)),
            );
            assert!(
                suggestions.items.is_empty(),
                "{}",
                suggestions.items[0].template
            );
        }
    }

    #[test]
    fn gives_the_repeated_task_a_short_name() {
        let result = cluster(
            [
                (
                    1,
                    "a",
                    "Review src/debit.ts for regressions and suggest focused unit tests",
                ),
                (
                    2,
                    "b",
                    "Review src/credit.ts for regressions and suggest focused unit tests",
                ),
                (
                    3,
                    "c",
                    "Review src/bank.ts for regressions and suggest focused unit tests",
                ),
            ]
            .into_iter(),
        );
        assert_eq!(result.items[0].name, "review-regressions");
    }
}
