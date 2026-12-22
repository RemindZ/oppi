//! Copy-on-upgrade. Never run a new Hindsight version against the live
//! volume. The old container and database remain intact after every switch.
use super::*;

const COPY: &str = "test -z \"$(ls -A /copy)\" && test -n \"$(find /source -name PG_VERSION -type f -print -quit)\" && cp -a /source/. /copy/";
const CHANGED: &str =
    "Hindsight bank counts changed during the switch. Pause saves in other sessions and retry.";
pub(super) const INTERRUPTED: &str =
    "A previous Hindsight switch did not finish. Preview /memory rollback before continuing.";
const RECOVER: &str = "Automatic recovery could not finish. Both databases were kept. Check Docker Desktop, then use /memory rollback if a switch is pending or /memory start if stopped.";

fn suffix() -> Result<String, String> {
    let mut random = [0_u8; 12];
    getrandom::getrandom(&mut random)
        .map_err(|_| "Could not allocate a unique database volume.")?;
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

fn copy(host: &mut dyn Host, current: &Service, dest: &str) -> Result<(), String> {
    // Only the stopped database and an empty volume are visible. All
    // arguments except the verified data volume names and image are fixed.
    let source = format!(
        "type=volume,source={},target=/source,readonly,volume-nocopy",
        current.volume
    );
    let target = format!("type=volume,source={dest},target=/copy,volume-nocopy");
    host.docker(&["run","--rm","--network","none","--read-only","--pull=never","--user","0:0",
        "--mount",&source,"--mount",&target,"--entrypoint","/bin/sh",&current.image,"-ec",COPY])
        .map_err(|_|"Could not copy the stopped Hindsight database. Check Docker disk space and the managed volume.")?;
    Ok(())
}

pub(super) fn maintain(
    host: &mut dyn Host,
    request: Request,
    names: &str,
) -> Result<String, String> {
    let has = |target: &str| names.lines().any(|name| name == target);
    if has(SWAP) {
        if request.action != Action::Rollback {
            return Err(INTERRUPTED.into());
        }
        return interrupted(host, has(NAME), request.confirmed);
    }
    if !has(NAME) {
        return Err("No OPPi-managed Hindsight installation found. Use /memory start for local setup, or update your custom service separately.".into());
    }
    let old = inspect(host, NAME)?;
    let installed = version(old.patch);
    if has(&old.parked()) {
        return Err("The backup container name is in use. Check Docker Desktop.".into());
    }
    let next = match request.action {
        action @ (Action::Update(_) | Action::Model(_)) => {
            let (patch, model, selecting) = match action {
                Action::Update(patch) => (patch, old.model.clone(), false),
                Action::Model(model) => {
                    if old.patch < CURRENT {
                        return Err("Use /memory update before setting a Hindsight model.".into());
                    }
                    if !request.confirmed {
                        return Ok(model::preview(model.as_ref()));
                    }
                    if model.is_none() && old.model.is_none() {
                        return Ok(
                            "Hindsight already uses local embeddings without a model.".into()
                        );
                    }
                    (old.patch, model, true)
                }
                _ => unreachable!(),
            };
            let target = version(patch);
            if !selecting && (old.patch == patch || old.patch > patch && !request.explicit) {
                return Ok(format!(
                    "Hindsight {installed} is {}. No changes made.{}",
                    if old.patch == patch {
                        "already installed"
                    } else {
                        "newer than the bundled release"
                    },
                    if old.running {
                        ""
                    } else {
                        " Use /memory start to start it."
                    }
                ));
            }
            if old.patch > patch {
                return Err("Updates cannot downgrade Hindsight. Use /memory rollback for the saved database.".into());
            }
            if !old.running {
                return Err(
                    "Start the current Hindsight service with /memory start --yes before updating."
                        .into(),
                );
            }
            if !request.confirmed {
                let extra = if patch > CURRENT {
                    "\nThis is a user-selected patch outside this OPPi release. Verify it before updating."
                } else {
                    ""
                };
                return Ok(format!(
                    "Update local Hindsight {installed} → {target}?\nDocker will verify the official image and copy the database. Allow room for another copy and pause memory use in other sessions. Recall pauses briefly. The old version and its notes stay available via /memory rollback.{extra}\nRun /memory update{} --yes to proceed.",
                    if request.explicit {
                        format!(" {target}")
                    } else {
                        String::new()
                    }
                ));
            }
            // Finish any network activity before taking the old service down.
            if let Some(model) = &model {
                model::check(model)?;
            }
            host.progress("Checking");
            let image = if selecting {
                old.image.clone()
            } else {
                fetch(host, patch)?
            };
            let baseline = host.banks()?;
            let volume = format!("{VOLUME}-{}", suffix()?);
            if stores(host)?.lines().any(|v| v == volume) {
                return Err("The new volume name is already in use.".into());
            }
            make_volume(host, &volume, patch)?;
            Target::Upgrade {
                patch,
                image,
                volume,
                baseline,
                model,
            }
        }
        Action::Rollback => {
            let previous = old
                .previous
                .as_deref()
                .ok_or("No earlier OPPi-managed Hindsight version is saved.")?;
            let backup = parked(previous);
            if !has(&backup) {
                return Err(
                    "The saved Hindsight container is missing. Check Docker Desktop.".into(),
                );
            }
            let saved = inspect(host, &backup)?;
            if saved.id != previous || saved.running || saved.volume == old.volume {
                return Err(
                    "The saved Hindsight service has changed. Check Docker Desktop.".into(),
                );
            }
            if !request.confirmed {
                return Ok(format!(
                    "Restore local Hindsight {installed} → {}?\nThis restores the earlier database and model ({}). Newer notes stay on a separate volume. They are not merged. Pause other sessions, then use /memory rollback --yes.",
                    version(saved.patch),
                    saved
                        .model
                        .as_ref()
                        .map(|m| format!("{} {}", m.provider, m.id))
                        .unwrap_or_else(|| "off".into())
                ));
            }
            Target::Restore(saved)
        }
        Action::Start => unreachable!(),
    };
    switch(host, &old, next)
}

enum Target {
    Upgrade {
        patch: u16,
        image: String,
        volume: String,
        baseline: Banks,
        model: Option<Model>,
    },
    Restore(Service),
}

fn rename(host: &mut dyn Host, id: &str, name: &str) -> Result<(), String> {
    host.docker(&["container", "rename", id, name]).map(|_| ())
}
fn start(host: &mut dyn Host, id: &str) -> Result<(), String> {
    host.progress("Starting");
    host.docker(&["container", "start", id])?;
    host.progress("Verifying");
    host.ready()
}
fn stop(host: &mut dyn Host, id: &str) -> Result<(), String> {
    host.progress("Stopping");
    host.docker(&["container", "stop", id]).map(|_| ())
}

// Always query again before stopping an instance during recovery. A
// failed 'start' can leave either a running or a stopped container.
fn park(host: &mut dyn Host, expected: &str) -> Result<(), String> {
    let current = inspect(host, NAME)?;
    if current.id != expected {
        return Err(RECOVER.into());
    }
    if current.running {
        stop(host, &current.id)?;
    }
    rename(host, &current.id, &current.parked())
}
fn interrupted(host: &mut dyn Host, has_current: bool, confirmed: bool) -> Result<String, String> {
    let saved = inspect(host, SWAP)?;
    if saved.running {
        return Err(RECOVER.into());
    }
    let active = has_current.then(|| inspect(host, NAME)).transpose()?;
    if let Some(current) = &active
        && (current.volume == saved.volume
            || current.previous.as_ref() != Some(&saved.id)
                && saved.previous.as_ref() != Some(&current.id))
    {
        return Err(RECOVER.into());
    }
    let release = version(saved.patch);
    if !confirmed {
        return Ok(format!(
            "Interrupted change. Restore Hindsight {release} and its original notes with /memory rollback --yes. Any newer notes remain on their own volume."
        ));
    }
    if let Some(current) = &active {
        park(host, &current.id)?;
    }
    rename(host, &saved.id, NAME)?;
    start(host, &saved.id)?;
    Ok(format!(
        "Recovered Hindsight {release}. Check /memory setup."
    ))
}

pub(super) fn verified_counts(banks: &Banks) -> String {
    let count = banks.len();
    let facts = banks.values().map(|n| u128::from(*n)).sum::<u128>();
    format!(
        "{count} {} and {facts} {}",
        if count == 1 { "bank" } else { "banks" },
        if facts == 1 { "fact" } else { "facts" }
    )
}

fn switch(host: &mut dyn Host, old: &Service, next: Target) -> Result<String, String> {
    if old.running {
        stop(host, &old.id)?;
    }
    let mut renamed = false;
    let mut candidate = None;
    let result = (|| -> Result<String, String> {
        if let Target::Upgrade { volume, .. } = &next {
            host.progress("Copying");
            copy(host, old, volume)?;
        }
        // This name is also a durable recovery marker if the terminal
        // or computer is closed part way through a switch.
        rename(host, &old.id, SWAP)?;
        renamed = true;
        let (id, patch, model) = match &next {
            Target::Upgrade {
                volume,
                patch,
                image,
                model,
                ..
            } => (
                create(host, volume, *patch, image, Some(&old.id), model.as_ref())?,
                *patch,
                model,
            ),
            Target::Restore(saved) => {
                rename(host, &saved.id, NAME)?;
                (saved.id.clone(), saved.patch, &saved.model)
            }
        };
        candidate = Some(id.clone());
        start(host, &id)?;
        let checked = inspect(host, NAME)?;
        if checked.id != id
            || !checked.running
            || checked.patch != patch
            || &checked.model != model
            || checked.volume == old.volume
        {
            return Err("Could not verify the new Hindsight container.".into());
        }
        let banks = host.banks()?;
        if let Target::Upgrade { baseline, .. } = &next
            && *baseline != banks
        {
            return Err(CHANGED.into());
        }
        rename(host, &old.id, &old.parked())?;
        let saved = match &next {
            Target::Upgrade { .. } => {
                "Use /memory rollback to review the saved version.".to_string()
            }
            Target::Restore(_) => format!("Newer notes remain in {}.", old.volume),
        };
        Ok(format!(
            "Hindsight {} is ready. Verified {}. {saved}",
            version(patch),
            verified_counts(&banks)
        ))
    })();
    let Err(reason) = result else {
        return result;
    };
    host.progress("Recovering");
    let restore = (|| -> Result<(), String> {
        if let Some(id) = candidate {
            park(host, &id)?;
        }
        if renamed {
            rename(host, &old.id, NAME)?;
        }
        if old.running {
            start(host, &old.id)?;
        }
        Ok(())
    })();
    match restore {
        Ok(()) => Err(format!(
            "{reason} Restored Hindsight {} and its original database.",
            version(old.patch)
        )),
        Err(_) => Err(format!("{reason} {RECOVER}")),
    }
}
