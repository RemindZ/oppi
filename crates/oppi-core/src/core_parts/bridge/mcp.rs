//! Local MCP façade shared by the official clients. Claude can only list schemas.
//! Agents operating via MCP ask the active OPPi turn for approval and execution.
use super::*;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, TcpListener, TcpStream};

fn inventory_answer(request: &Value, tools: &Value, agent: Option<&Channel>) -> io::Result<Value> {
    let result = match request["method"].as_str() {
        Some("initialize") => json!({"protocolVersion":request["params"]["protocolVersion"],
            "serverInfo":{"name":"oppi-inventory","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}}),
        Some("tools/list") => json!({"tools":tools}),
        Some("ping") => json!({}),
        Some("tools/call") => match agent {
            Some(channel) => channel.request(&request["params"])?,
            None => {
                json!({"isError":true,"content":[{"type":"text","text":"Only OPPi can run tools."}]})
            }
        },
        _ => {
            return Ok(
                json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32601,"message":"Unsupported inventory request"}}),
            );
        }
    };
    Ok(json!({"jsonrpc":"2.0","id":request["id"],"result":result}))
}

/// Standalone mode of the same server binary. No project, shell, model or account access.
pub fn serve_tools(agent: bool) -> io::Result<()> {
    use std::io::*;
    let path = Path::new("oppi-tools.json");
    let info = path.symlink_metadata()?;
    if !info.is_file() || info.len() > 4 * 1024 * 1024 {
        return Err(ErrorKind::InvalidData.into());
    }
    let tools: Value = serde_json::from_reader(fs::File::open(path)?)?;
    if !tools.is_array() {
        return Err(ErrorKind::InvalidData.into());
    }
    let channel = if agent {
        let path = Path::new("oppi-channel.json");
        let info = path.symlink_metadata()?;
        if !info.is_file() || info.len() > 256 {
            return Err(ErrorKind::InvalidData.into());
        }
        Some(serde_json::from_reader(fs::File::open(path)?)?)
    } else {
        None
    };
    let mut reader = stdin().lock();
    let mut out = stdout().lock();
    loop {
        let mut line = Vec::new();
        if reader
            .by_ref()
            .take(1024 * 1024)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        if !line.ends_with(b"\n") {
            return Err(ErrorKind::InvalidData.into());
        }
        let request: Value = serde_json::from_slice(&line)?;
        if request.get("id").is_some() {
            writeln!(
                out,
                "{}",
                inventory_answer(&request, &tools, channel.as_ref())?
            )?;
            out.flush()?;
        }
    }
    Ok(())
}

pub(super) struct Inventory {
    pub manifest: Vec<Value>,
    pub names: BTreeMap<String, String>,
}

impl Inventory {
    pub fn new(prefix: &str, tools: &BTreeMap<String, ToolDefinition>) -> Self {
        let mut manifest = Vec::new();
        let mut names = BTreeMap::new();
        for (i, (name, def)) in tools.iter().enumerate() {
            let short = if name.len() <= 50 && !name.starts_with("oppi_alias_") {
                name.clone()
            } else {
                format!("oppi_alias_{i}")
            };
            let mut schema = provider_tool_parameters(def);
            if let Some(fields) = schema.as_object_mut() {
                for key in ["oneOf", "anyOf", "allOf"] {
                    fields.remove(key);
                }
                fields.entry("type").or_insert(json!("object"));
                fields.entry("properties").or_insert(json!({}));
            }
            manifest.push(json!({"name":short,"inputSchema":schema,"description":def.description.as_deref().unwrap_or(&def.name)}));
            names.insert(format!("{prefix}{short}"), name.clone());
        }
        Self { manifest, names }
    }

    pub fn configure(&self, run: &Run<'_>, mode: &str) -> Result<Value, String> {
        let exe = std::env::current_exe().map_err(|_| BROKEN)?;
        run.file(
            "oppi-tools.json",
            json!(self.manifest).to_string().as_bytes(),
        )?;
        Ok(json!({"command":exe,"args":[mode]}))
    }
}

const BROKEN: &str = "Could not connect OPPi tools to the subscription client.";

// Only tools/call crosses this short-lived loopback channel. Its random key
// stays in the private working directory, outside tool arguments and prompts.
#[derive(Serialize, Deserialize)]
struct Channel {
    port: u16,
    key: String,
}

fn receive(stream: &TcpStream, limit: u64) -> io::Result<Value> {
    let mut line = Vec::new();
    BufReader::new(stream)
        .take(limit)
        .read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&line)?)
}

impl Channel {
    fn request(&self, params: &Value) -> io::Result<Value> {
        let mut stream = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(3),
        )?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        stream.set_read_timeout(Some(Duration::from_secs(310)))?;
        writeln!(stream, "{}", json!({"key":self.key,"params":params}))?;
        receive(&stream, 8 * 1024 * 1024)
    }
}

pub(super) struct Tools {
    listener: TcpListener,
    channel: Channel,
}

pub(super) struct Pending {
    pub id: String,
    stream: TcpStream,
}
impl Pending {
    pub fn answer(mut self, msg: &Value) -> Result<(), String> {
        if msg["role"] != "tool" || msg["tool_call_id"] != self.id {
            return Err(BROKEN.into());
        }
        let result = json!({"isError":msg["is_error"]==true,"content":[{"type":"text","text":msg["content"]}]});
        writeln!(self.stream, "{result}")
            .map_err(|_| "The subscription client stopped waiting for the tool.".into())
    }
}

impl Tools {
    pub fn local() -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| BROKEN)?;
        listener.set_nonblocking(true).map_err(|_| BROKEN)?;
        let channel = Channel {
            port: listener.local_addr().map_err(|_| BROKEN)?.port(),
            key: process::nonce()?,
        };
        Ok(Self { listener, channel })
    }

    pub fn config(&self) -> Value {
        json!(self.channel)
    }

    pub fn request(
        &self,
        names: &BTreeMap<String, String>,
    ) -> Result<Option<(Pending, Value)>, String> {
        let (stream, _) = match self.listener.accept() {
            Ok(client) => client,
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(None),
            Err(_) => return Err(BROKEN.into()),
        };
        stream.set_nonblocking(false).map_err(|_| BROKEN)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| BROKEN)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .map_err(|_| BROKEN)?;
        let Ok(request) = receive(&stream, 2 * 1024 * 1024) else {
            return Ok(None);
        };
        if request["key"] != self.channel.key {
            return Ok(None);
        }
        let params = &request["params"];
        let name = params["name"]
            .as_str()
            .and_then(|n| names.get(n))
            .ok_or("Unknown OPPi tool requested via MCP.")?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return Err(BROKEN.into());
        }
        let id = format!("oppi_{}", process::nonce()?);
        let call = json!({"id":id,"type":"function","function":{"name":name,"arguments":args}});
        Ok(Some((Pending { id, stream }, call)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_issued_names_and_matching_turn_results_cross_the_local_channel() {
        let tools = Tools::local().unwrap();
        let names = BTreeMap::from([("read".to_string(), "oppi__read_file".to_string())]);
        let request = |key: &str, name: &str, args: Value| {
            let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, tools.channel.port)).unwrap();
            let params = json!({"name":name,"arguments":args});
            writeln!(socket, "{}", json!({"key":key,"params":params})).unwrap();
            let result = tools.request(&names);
            (socket, result)
        };
        let key = &tools.channel.key;
        assert!(
            request("another-session", "read", json!({}))
                .1
                .unwrap()
                .is_none()
        );
        assert!(request(key, "foreign", json!({})).1.is_err());
        assert!(request(key, "read", json!([])).1.is_err());
        let (socket, result) = request(key, "read", json!({"path":"note.txt"}));
        let (pending, call) = result.unwrap().unwrap();
        assert_eq!(call["function"]["name"], "oppi__read_file");
        assert_eq!(call["id"], pending.id);
        assert!(
            pending
                .answer(&json!({"role":"tool","tool_call_id":"other","content":"private"}))
                .is_err()
        );
        assert!(receive(&socket, 4096).is_err());
    }
}
