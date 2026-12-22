//! Project-local inspection. Only the diagnostic metadata crosses the RPC boundary.
//! Never send prompts, skill bodies or full event logs to the doctor.
use super::*;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SkillLoad {
    pub name: String,
    pub path: Option<String>,
    pub chars: usize,
    pub manual: bool,
    pub clipped: bool,
}

impl SkillLoad {
    pub(super) fn new(skill: &SkillCandidate, chars: usize, manual: bool, clipped: bool) -> Self {
        Self {
            name: skill.reference.name.clone(),
            path: skill.reference.path.clone(),
            chars,
            manual,
            clipped: clipped || skill.content.chars().count() > MAX_SKILL_CONTENT_CHARS,
        }
    }
}

pub(super) fn skill_metadata(loads: &[SkillLoad]) -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            "skills".into(),
            loads
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(","),
        ),
        ("skillLoads".into(), json!(loads).to_string()),
    ])
}

#[derive(Default)]
struct Usage {
    automatic: usize,
    manual: usize,
    clipped: usize,
    chars: usize,
    sessions: BTreeSet<ThreadId>,
}

impl Runtime {
    // Each event belongs to exactly one thread. Inherited fork history is not counted twice.
    pub(super) fn project_events<'a>(
        &'a self,
        cwd: &'a str,
    ) -> impl Iterator<Item = (&'a Thread, &'a [Event])> {
        self.threads
            .values()
            .filter(move |thread| thread.project.cwd == cwd)
            .map(|thread| (thread, self.event_store.thread_slice(&thread.id)))
    }

    pub fn skill_doctor(&self, params: SkillListParams) -> Result<Value, RuntimeError> {
        let cwd = &self
            .thread(params.thread_id.as_deref().unwrap_or_default())?
            .project
            .cwd;
        let mut usage: BTreeMap<(String, Option<String>), Usage> = BTreeMap::new();
        let mut legacy = 0;
        let mut loads = 0;
        let mut total_chars = 0;
        for (thread, events) in self.project_events(cwd) {
            for event in events {
                let EventKind::Diagnostic { diagnostic } = &event.kind else {
                    continue;
                };
                let Some(measured) = diagnostic.metadata.get("skillLoads") else {
                    if diagnostic.message.ends_with("skill instructions injected") {
                        legacy += 1;
                    }
                    continue;
                };
                if let Ok(rows) = serde_json::from_str::<Vec<SkillLoad>>(measured) {
                    for row in rows {
                        let stat = usage.entry((row.name, row.path)).or_default();
                        stat.sessions.insert(thread.id.clone());
                        stat.chars += row.chars;
                        if row.clipped {
                            stat.clipped += 1;
                        }
                        if row.manual {
                            stat.manual += 1;
                        } else {
                            stat.automatic += 1;
                        }
                        loads += 1;
                        total_chars += row.chars;
                    }
                }
            }
        }
        let mut issues = Vec::new();
        let mut candidates = builtin_skill_candidates();
        candidates.extend(scan_skill_candidates(user_skill_roots(), &mut issues));
        candidates.extend(scan_skill_candidates(project_skill_roots(cwd), &mut issues));
        candidates.extend(plugin_skill_candidates(Some(cwd)));
        issues.sort_by(|x, y| x["path"].as_str().cmp(&y["path"].as_str()));
        issues.dedup();
        let mut items = Vec::new();
        for (active, shadowed) in resolve_skill_candidates(candidates) {
            let reference = &active.reference;
            let stat = usage
                .remove(&(reference.name.clone(), reference.path.clone()))
                .unwrap_or_default();
            let section_chars = skill_injection_section(&active).chars().count();
            let shadows: Vec<_> = shadowed
                .iter()
                .filter(|s| s.path != reference.path)
                .map(|s| json!({"source":s.source,"path":s.path}))
                .collect();
            items.push(json!({
                "name":reference.name,"path":reference.path,"source":reference.source,
                "sectionChars":section_chars,"sectionTokens":section_chars.div_ceil(4),
                "manualOnly":manual_only(&active),"truncated":active.content.chars().count()>MAX_SKILL_CONTENT_CHARS,
                "manual":stat.manual,"automatic":stat.automatic,"sessions":stat.sessions.len(),"clipped":stat.clipped,
                "contextChars":stat.chars,"estimatedTokens":stat.chars.div_ceil(4),"shadowed":shadows
            }));
        }
        let historical: usize = usage
            .values()
            .map(|stat| stat.automatic + stat.manual)
            .sum();
        Ok(
            json!({"items":items, "issues":issues,"loads":loads,"contextChars":total_chars,"estimatedTokens":total_chars.div_ceil(4),
            "unmeasuredTurns":legacy,"inactiveLoads":historical,"perSkillLimit":MAX_SKILL_CONTENT_CHARS,"turnLimit":MAX_SKILL_INJECTION_CHARS}),
        )
    }
}
