//! Runtime-owned Hindsight adapter. Hoppi only presents the current project bank.
//! A bank is created on the first write. Neither startup nor inspection mutates it.
use oppi_core::{MemoryBackendRawResult, MemoryBackendRunner};
use oppi_protocol::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

type RecallIndex = Arc<Mutex<BTreeMap<String, Vec<(String, Option<f64>)>>>>;
mod client;
mod records;
mod visualizer;
use client::Client;

const BACKEND: &str = "hindsight";
const ADAPTER: &str = "hindsight-rest-v1";
const ACTIVE: &str = "oppi:active";
const PIN: &str = "oppi:pinned";
const OWNED: &str = "oppi:record";
type Result<T> = std::result::Result<T, RuntimeError>;
type Response = Result<MemoryBackendRawResult>;

fn failure(message: &str) -> RuntimeError {
    RuntimeError::new(
        "hindsight_unavailable",
        RuntimeErrorCategory::Unavailable,
        message,
    )
}
fn rejected(message: &str) -> RuntimeError {
    RuntimeError::new(
        "hindsight_input",
        RuntimeErrorCategory::InvalidRequest,
        message,
    )
}
fn content_hash(value: &str) -> String {
    use ring::digest::{SHA256, digest};
    digest(&SHA256, value.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn fingerprint(value: &str) -> String {
    content_hash(value)[..24].to_string()
}
fn project_bank(cwd: &str) -> Result<String> {
    let path = Path::new(cwd)
        .canonicalize()
        .map_err(|_| rejected("Choose an existing project for Hindsight."))?;
    let key = path
        .to_str()
        .ok_or_else(|| rejected("Hindsight needs a UTF-8 project path."))?;
    #[cfg(windows)]
    let key = key
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
        .to_lowercase();
    Ok(format!("oppi-{}", fingerprint(&key)))
}

pub(super) struct Hindsight {
    client: Result<Client>,
    portal: visualizer::Portal,
    last_recall: RecallIndex,
}

// Never print credentials or dashboard capabilities.
impl std::fmt::Debug for Hindsight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hindsight")
    }
}

impl Hindsight {
    pub(super) fn new() -> Self {
        Self {
            client: Client::from_env(),
            portal: visualizer::Portal::default(),
            last_recall: Default::default(),
        }
    }

    fn bank(&self, thread: &Thread) -> Result<Bank> {
        Ok(Bank {
            project: Path::new(&thread.project.cwd)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Current project")
                .into(),
            client: self.client.clone()?,
            last_recall: self.last_recall.clone(),
            id: project_bank(&thread.project.cwd)?,
        })
    }
}

#[derive(Clone)]
struct Bank {
    project: String,
    client: Client,
    last_recall: RecallIndex,
    id: String,
}

impl Bank {
    fn read(&self, route: &str, query: &[(&str, &str)]) -> Result<Option<Value>> {
        self.client.request(&self.id, "GET", route, query, None)
    }

    fn write(&self, method: &str, route: &str, data: Value) -> Result<Value> {
        self.client
            .request(&self.id, method, route, &[], Some(data))?
            .ok_or_else(|| failure("Hindsight did not acknowledge the update."))
    }

    fn ensure(&self) -> Result<()> {
        if self.read("config", &[])?.is_none() {
            let mut options = json!({"name":self.id});
            if !self.client.server_defaults {
                options["retain_extraction_mode"] = json!("chunks");
                options["enable_observations"] = json!(false);
            }
            self.write("PUT", "", options)?;
        }
        Ok(())
    }

    fn extraction(&self, params: &MemoryBackendExtractionParams) -> Result<Value> {
        let config = self.read("config", &[])?;
        let current = config.as_ref().map(|c| &c["config"]);
        let named = current.is_some_and(|c| {
            c["retain_default_strategy"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
        });
        let mode = match current.and_then(|c| c["retain_extraction_mode"].as_str()) {
            _ if named => "server strategy",
            Some("chunks") => "chunks",
            Some("concise") => "facts",
            Some("verbose" | "verbatim" | "custom") => "server extraction",
            None if config.is_none() && !self.client.server_defaults => "chunks",
            None if config.is_none() => "server defaults",
            _ => {
                return Err(failure(
                    "Hindsight did not return a recognized extraction setting.",
                ));
            }
        };
        let Some(choice) = params.mode else {
            return Ok(
                json!({"mode":mode,"message":format!("This project uses {mode}. Use /memory model to choose a service model, then /memory extraction facts or /memory extraction chunks.")}),
            );
        };
        let (target, value, effect) = match choice {
            MemoryExtraction::Facts => (
                "facts",
                "concise",
                "Hindsight will send new and edited notes, including any enabled turn capture, to its configured model. This may use plan allowance or incur API charges. Set up /memory model first.",
            ),
            MemoryExtraction::Chunks => (
                "chunks",
                "chunks",
                "Hindsight will embed new and edited notes without a fact extraction model.",
            ),
        };
        if named {
            return Err(rejected(
                "A server-defined strategy controls extraction for this bank. Change that strategy in Hindsight.",
            ));
        }
        if !params.confirmed {
            return Ok(
                json!({"mode":mode,"message":format!("This project  ·  {mode} → {target}\n{effect}\nAutomatic observations will be off. Existing notes will not be reprocessed.\nUse /memory extraction {target} --yes to apply.")}),
            );
        }
        let settings = json!({"retain_extraction_mode":value,"enable_observations":false});
        if config.is_none() {
            let mut options = settings;
            options["name"] = json!(self.id);
            self.write("PUT", "", options)?;
        } else {
            self.write("PATCH", "config", json!({"updates":settings}))?;
        }
        let saved = self.read("config", &[])?.unwrap_or_default();
        if saved["config"]["retain_extraction_mode"] != value
            || saved["config"]["enable_observations"] != false
        {
            return Err(failure(
                "Hindsight could not verify the new setting. Check /memory extraction.",
            ));
        }
        Ok(json!({"mode":target,"message":format!("Project extraction  ·  {target}. {effect}")}))
    }

    fn status(&self) -> Result<Value> {
        let count = |tag: &str| -> Result<Option<u64>> {
            let Some(result) = self.read("documents", &[("tags", tag), ("limit", "1")])? else {
                return Ok(None);
            };
            result["total"]
                .as_u64()
                .map(Some)
                .ok_or_else(|| failure("Expected the Hindsight document list. Check the API URL."))
        };
        let active = count(ACTIVE)?;
        let pinned = if active.unwrap_or_default() > 0 {
            count(PIN)?.unwrap_or_default()
        } else {
            0
        };
        Ok(
            json!({"enabled":true,"initialized":active.is_some(),"backend":BACKEND,"scope":"project",
            "storePath":format!("Hindsight · {} · {}",if self.client.local {"local"}else{"remote"},self.id),
            "projectId":self.id,"memoryCount":active.unwrap_or_default(),"pinnedCount":pinned}),
        )
    }

    fn reply(&self, mut payload: Value) -> Response {
        if payload["status"].is_null() {
            payload["status"] = self.status()?;
        }
        Ok(MemoryBackendRawResult {
            backend: BACKEND.into(),
            adapter_kind: Some(ADAPTER.into()),
            value: payload,
        })
    }
}

impl MemoryBackendRunner for Hindsight {
    fn adapter_info(&self) -> MemoryBackendAdapterInfo {
        use MemoryBackendOperation::*;
        MemoryBackendAdapterInfo {
            id: BACKEND.into(),
            kind: ADAPTER.into(),
            embedded: false,
            operations: vec![
                Status, Recall, Remember, List, Dashboard, Forget, Pin, Update, Supersede,
            ],
            diagnostics: vec![],
        }
    }
    fn status(&self, thread: &Thread, params: &MemoryBackendStatusParams) -> Response {
        let bank = self.bank(thread)?;
        let mut status = bank.status()?;
        if params.include_version
            && let Some(version) = bank.client.api_version()
        {
            status["backendVersion"] = Value::String(version);
        }
        bank.reply(json!({"status":status}))
    }
    fn recall(&self, thread: &Thread, p: &MemoryBackendRecallParams) -> Response {
        let mut bank = self.bank(thread)?;
        if p.automatic {
            bank.client.limit_automatic(false);
        }
        bank.recall(p)
    }
    fn remember(&self, thread: &Thread, p: &MemoryBackendRememberParams) -> Response {
        let mut bank = self.bank(thread)?;
        if p.automatic {
            bank.client.limit_automatic(true);
        }
        bank.remember(p)
    }
    fn list(&self, thread: &Thread, p: &MemoryBackendListParams) -> Response {
        self.bank(thread)?.list(p)
    }
    fn extraction(&self, thread: &Thread, params: &MemoryBackendExtractionParams) -> Result<Value> {
        self.bank(thread)?.extraction(params)
    }
    fn map(&self, thread: &Thread) -> Result<Value> {
        self.bank(thread)?.snapshot()
    }
    fn document(&self, thread: &Thread, id: &str) -> Result<Value> {
        let record = self.bank(thread)?.require_record(id)?;
        if !records::active(&record) {
            return Err(rejected(
                "This document has been replaced. Refresh the list.",
            ));
        }
        Ok(record)
    }
    fn dashboard(&self, thread: &Thread, _: &MemoryBackendDashboardParams) -> Response {
        let bank = self.bank(thread)?;
        let status = bank.status()?;
        let url = self.portal.open(&bank)?;
        bank.reply(json!({"sessionUrl":url,"status":status}))
    }
    fn forget(&self, thread: &Thread, p: &MemoryBackendForgetParams) -> Response {
        self.bank(thread)?.forget(&p.id)
    }
    fn pin(&self, thread: &Thread, p: &MemoryBackendPinParams) -> Response {
        self.bank(thread)?.edit(
            &p.id,
            MemoryRecordPatch {
                pinned: Some(p.pinned),
                ..Default::default()
            },
        )
    }
    fn update(&self, thread: &Thread, p: &MemoryBackendUpdateParams) -> Response {
        self.bank(thread)?.edit(&p.id, p.patch.clone())
    }
    fn supersede(&self, thread: &Thread, p: &MemoryBackendSupersedeParams) -> Response {
        self.bank(thread)?.edit(
            &p.id,
            MemoryRecordPatch {
                superseded_by: Some(p.superseded_by.clone()),
                ..Default::default()
            },
        )
    }
    fn consolidate(&self, _: &Thread, _: &MemoryBackendConsolidateParams) -> Response {
        Err(rejected(
            "Hindsight manages indexing and consolidation on the service. Check /memory status.",
        ))
    }
    fn sync(&self, _: &Thread, _: &MemoryBackendSyncParams) -> Response {
        Err(rejected(
            "Hindsight uses a project bank. Git sync is available only for legacy Node storage.",
        ))
    }
}
