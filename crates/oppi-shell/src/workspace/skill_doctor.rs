use super::*;

pub(crate) fn skill_doctor(session: &mut ShellSession, query: &str) -> Result<Report, String> {
    let mut data = session
        .rpc
        .request("skills/doctor", json!({"threadId":session.thread_id}))?;
    let filter = query.trim().trim_start_matches("/skill:").to_lowercase();
    let mut report = Report::default();
    let mut rows = Vec::new();
    if let Some(items) = data["items"].as_array_mut() {
        items.retain(|i| {
            ["name", "path", "source"].iter().any(|key| {
                i[key]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(&filter))
            })
        });
        items.sort_by_key(|i| std::cmp::Reverse(i["contextChars"].as_u64().unwrap_or_default()));
        rows = items.clone();
    }
    let old = data["unmeasuredTurns"].as_u64().unwrap_or_default();
    let inactive = data["inactiveLoads"].as_u64().unwrap_or_default();
    report.add("PROJECT USAGE","Instructions",format!("{} loads  ·  ~{} tokens",data["loads"],data["estimatedTokens"]),
        format!("{} chars across project sessions. Estimates use 4 chars per token and exclude repeated history and separators.",data["contextChars"]));
    if old + inactive > 0 {
        report.add("PROJECT USAGE","History",format!("{old} older turns  ·  {inactive} inactive loads"),"Older turns lack measurements. Past loads from moved or removed skills only count toward the total.");
    }
    if let Some(issues) = data["issues"].as_array_mut() {
        issues.retain(|i| {
            i["path"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .contains(&filter)
        });
        for row in issues {
            let path = clean_text(row["path"].as_str().unwrap_or_default());
            report.add(
                "CHECK THESE",
                "Skipped",
                row["issue"].as_str().unwrap_or_default(),
                &path,
            );
            if !session.terminal_ui_active {
                report.add("CHECK THESE", "Location", path, "");
            }
        }
    }
    for i in &rows {
        let name = clean_text(i["name"].as_str().unwrap_or("?"));
        let path = clean_text(i["path"].as_str().unwrap_or("?"));
        let shadows = i["shadowed"].as_array().into_iter().flatten();
        if i["truncated"] == true || i["clipped"].as_u64().unwrap_or_default() > 0 {
            report.add("CHECK THESE",&name,"Instructions clipped",format!("Shorten SKILL.md or move detail into references. {} chars per skill, {} per turn.",data["perSkillLimit"],data["turnLimit"]));
        }
        for other in shadows {
            let other_path = clean_text(other["path"].as_str().unwrap_or("unknown file"));
            report.add(
                "CHECK THESE",
                &name,
                format!("Shadows {other_path}"),
                format!("Using {path}"),
            );
        }
    }
    if rows.is_empty() {
        report.add(
            "SKILLS",
            "No match",
            clean_text(query),
            "Run /skill-doctor without a filter to see every skill.",
        );
    }
    for i in rows {
        let name = clean_text(i["name"].as_str().unwrap_or("?"));
        let path = clean_text(i["path"].as_str().unwrap_or("?"));
        let source = match i["source"].as_str() {
            Some("builtIn") => "built-in",
            Some(v) => v,
            None => "other",
        };
        let manual = if i["manualOnly"] == true {
            " · manual only"
        } else {
            ""
        };
        let value = if i["sessions"] == 0 {
            format!("Unused  ·  ~{} tokens per load", i["sectionTokens"])
        } else {
            format!(
                "{} manual  ·  {} auto  ·  ~{} tokens",
                i["manual"], i["automatic"], i["estimatedTokens"]
            )
        };
        let details = format!(
            "{source}{manual}  ·  {} sessions  ·  {} chars loaded  ·  {path}",
            i["sessions"], i["contextChars"]
        );
        report.add("SKILLS BY CONTEXT", &name, value, &details);
        if !session.terminal_ui_active {
            report.add("SKILLS BY CONTEXT", "", details, "");
        }
    }
    report.data = data;
    Ok(report)
}
