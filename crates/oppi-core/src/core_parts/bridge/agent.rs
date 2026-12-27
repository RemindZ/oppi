//! Hold a native agent session across OPPi tool calls and permission prompts.
use super::*;

const BROKEN: &str = "The subscription agent ended before OPPi could confirm the result.";

pub(super) struct Completion {
    pub text: String,
    pub usage: Option<ProviderTokenUsage>,
}

// An active turn can pause on an OPPi approval. Only this in-memory handle follows
// the pause. The client, control channel and key never enter a replay snapshot.
#[derive(Clone)]
pub(crate) struct Session(Arc<Mutex<Running>>);
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Subscription agent session")
    }
}

struct Running {
    _owner: Arc<str>,
    events: mpsc::Receiver<Event>,
    tools: mcp::Tools,
    names: BTreeMap<String, String>,
    pending: Option<mcp::Pending>,
    initialized: bool,
    previous: String,
    _worker: WaitForClient,
}

// Drop the owner, event receiver and pending socket first. Wait for the worker
// to terminate the process and remove the private files before OPPi can exit.
struct WaitForClient(Option<std::thread::JoinHandle<()>>);
impl Drop for WaitForClient {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take() {
            let _ = worker.join();
        }
    }
}

pub(super) enum Event {
    Ready,
    Text(String),
    Done(Result<Completion, String>),
}

impl Session {
    fn start(client: Client, provider: &OpenAiCompatibleModelProvider) -> Result<Self, String> {
        let owner: Arc<str> = match &provider.bridge_scope {
            Some(scope) => Arc::from(&*scope.upgrade().ok_or(BROKEN)?),
            None => Arc::from(
                std::env::current_dir()
                    .map_err(|_| BROKEN)?
                    .to_str()
                    .ok_or(BROKEN)?,
            ),
        };
        let weak = Arc::downgrade(&owner);
        let tools = mcp::Tools::local()?;
        let channel = tools.config();
        let inventory = mcp::Inventory::new("", &provider.tools);
        let names = inventory.names.clone();
        let cfg = provider.config.clone();
        let messages = provider.messages.clone();
        let (tx, events) = mpsc::sync_channel(32);
        let worker = std::thread::spawn(move || {
            let result = Run::new(client, Some(&weak), &cfg.auth_source).and_then(|run| {
                let server = if inventory.manifest.is_empty() {
                    None
                } else {
                    run.file("oppi-channel.json", channel.to_string().as_bytes())?;
                    Some(inventory.configure(&run, "--oppi-agent-tools")?)
                };
                match client {
                    Client::Google => {
                        google::run_agent(&run, &cfg, inventory, server, messages, &tx)
                    }
                    Client::Kiro => kiro::run_agent(&run, &cfg, inventory, server, messages, &tx),
                    _ => unreachable!(),
                }
            });
            let _ = tx.send(Event::Done(result));
        });
        Ok(Self(Arc::new(Mutex::new(Running {
            _owner: owner,
            events,
            tools,
            names,
            pending: None,
            initialized: false,
            previous: String::new(),
            _worker: WaitForClient(Some(worker)),
        }))))
    }
}

pub(super) fn turn(
    client: Client,
    provider: &mut OpenAiCompatibleModelProvider,
    updates: Option<&mpsc::SyncSender<String>>,
) -> Result<Reply, RuntimeError> {
    let session = match provider.subscription_agent.take() {
        Some(session) => session,
        None => Session::start(client, provider).map_err(failed)?,
    };
    let mut state = session.0.lock().map_err(|_| failed(BROKEN))?;
    if let Some(pending) = state.pending.take() {
        let last = provider.messages.last().ok_or_else(|| failed(BROKEN))?;
        pending.answer(last).map_err(failed)?;
    }
    let mut text = String::new();
    let mut chunks = 0;
    let mut usage = None;
    let mut message = json!({"role":"assistant"});
    loop {
        if provider
            .bridge_scope
            .as_ref()
            .is_some_and(|s| s.strong_count() == 0)
        {
            return Err(failed("OPPi stopped the subscription request."));
        }
        match state.events.recv_timeout(Duration::from_millis(20)) {
            Ok(Event::Ready) => state.initialized = true,
            Ok(Event::Text(delta)) => {
                forward_delta(updates, &delta)?;
                text.push_str(&delta);
                chunks += 1;
            }
            Ok(Event::Done(result)) => {
                let result = result.map_err(failed)?;
                let answer = result
                    .text
                    .strip_prefix(&state.previous)
                    .ok_or_else(|| failed(BROKEN))?;
                if !text.is_empty() && answer.trim_end() != text.trim_end() {
                    return Err(failed(BROKEN));
                }
                text = answer.into();
                usage = result.usage;
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(failed(BROKEN)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if state.initialized
                    && let Some((pending, call)) =
                        state.tools.request(&state.names).map_err(failed)?
                {
                    state.previous.push_str(&text);
                    state.pending = Some(pending);
                    message["tool_calls"] = json!([call]);
                    break;
                }
            }
        }
    }
    message["content"] = json!(text);
    let step = parse_openai_compatible_message(&message, &provider.tools)?;
    if state.pending.is_some() {
        drop(state);
        provider.subscription_agent = Some(session);
    }
    Ok(Reply {
        step,
        message,
        usage,
        chunks,
        limits: BTreeMap::new(),
    })
}
