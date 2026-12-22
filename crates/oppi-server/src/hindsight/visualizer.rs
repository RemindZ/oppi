//! Hoppi serves an in-memory, read-only view of one Hindsight bank. The API key
//! is never sent to the browser. Closing OPPi ends the loopback session.
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

impl Bank {
    pub(super) fn snapshot(&self) -> Result<Value> {
        let status = self.status()?;
        let limit = "180";
        let graph = if status["memoryCount"] == 0 {
            json!({"table_rows":[],"edges":[]})
        } else {
            self.read("graph", &[("tags", ACTIVE), ("limit", limit)])?
                .ok_or_else(|| failure("Hindsight graph unavailable."))?
        };
        let rows = graph["table_rows"]
            .as_array()
            .ok_or_else(|| failure("This Hindsight server did not include graph details."))?;
        let recent = self
            .last_recall
            .lock()
            .ok()
            .and_then(|r| r.get(&self.id).cloned())
            .unwrap_or_default();
        let mut nodes = Vec::new();
        let mut ids = BTreeSet::new();
        for row in rows {
            let Some(mut item) = records::record_from(row).filter(records::active) else {
                continue;
            };
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            if !ids.insert(id) {
                continue;
            }
            let key = item["id"].take();
            if let Some((index, (_, score))) = recent
                .iter()
                .enumerate()
                .find(|(_, pair)| !pair.0.is_empty() && pair.0 == id)
            {
                item["rank"] = json!(index + 1);
                item["score"] = json!(score);
            }
            if let Some(fields) = item.as_object_mut() {
                fields.remove("passageId");
            }
            item["recordId"] = key;
            item["id"] = json!(id);
            item["date"] = row["mentioned_at"]
                .as_str()
                .map(|s| json!(s))
                .unwrap_or_else(|| row["created_at"].clone());
            item["entities"] = row["entities"].clone();
            item["type"] = row["fact_type"].clone();
            item["proofs"] = row["proof_count"].clone();
            nodes.push(item);
        }
        let mut pairs = BTreeSet::new();
        let mut edges = Vec::new();
        for edge in graph["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| &e["data"])
        {
            let (Some(a), Some(b)) = (edge["source"].as_str(), edge["target"].as_str()) else {
                continue;
            };
            if a == b || !ids.contains(a) || !ids.contains(b) {
                continue;
            }
            let kind = edge["linkType"].as_str().unwrap_or("related");
            let entity = edge["entityName"].as_str().unwrap_or_default();
            if !pairs.insert((a.min(b), a.max(b), kind, entity)) {
                continue;
            }
            edges.push(
                json!({"source":a,"target":b,"type":kind,"entity":entity,"weight":edge["weight"]}),
            );
        }
        edges.sort_by(|a, b| {
            b["weight"]
                .as_f64()
                .unwrap_or(0.0)
                .total_cmp(&a["weight"].as_f64().unwrap_or(0.0))
        });
        let total_edges = edges.len();
        edges.truncate(1600);
        Ok(
            json!({"bank":self.id,"project":self.project,"local":self.client.local,"status":status,"nodes":nodes,"edges":edges,
            "totalUnits":graph["total_units"],"totalEdges":total_edges,"limit":180}),
        )
    }
}

#[derive(Default)]
pub(super) struct Portal(Mutex<Option<Session>>);

struct Session {
    bank: String,
    url: String,
    active: Arc<AtomicBool>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

impl Portal {
    pub(super) fn open(&self, bank: &Bank) -> Result<String> {
        let mut current = self
            .0
            .lock()
            .map_err(|_| failure("Restart OPPi to reset Hoppi."))?;
        if let Some(session) = current
            .as_ref()
            .filter(|s| s.bank == bank.id && s.active.load(Ordering::Acquire))
        {
            return Ok(session.url.clone());
        }
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|_| failure("Could not start Hoppi on localhost."))?;
        listener
            .set_nonblocking(true)
            .map_err(|_| failure("Could not configure the local Hoppi listener."))?;
        let host = listener
            .local_addr()
            .map_err(|_| failure("Could not find the Hoppi port."))?
            .to_string();
        let mut seed = [0u8; 32];
        getrandom::getrandom(&mut seed)
            .map_err(|_| failure("Could not create an access key for Hoppi."))?;
        let token = seed.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let url = format!("http://{host}/#{token}");
        let active = Arc::new(AtomicBool::new(true));
        let running = active.clone();
        let view = bank.clone();
        std::thread::Builder::new()
            .name("oppi-hoppi".into())
            .spawn(move || {
                let mut last = Instant::now();
                let mut visible = BTreeSet::new();
                while running.load(Ordering::Acquire)
                    && last.elapsed() < Duration::from_secs(45 * 60)
                {
                    match listener.accept() {
                        Ok((socket, peer)) if peer.ip().is_loopback() => {
                            if serve(socket, &host, &token, &view, &mut visible).unwrap_or_default()
                            {
                                last = Instant::now();
                            }
                        }
                        Ok(_) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::park_timeout(Duration::from_millis(85))
                        }
                        Err(_) => break,
                    }
                }
                running.store(false, Ordering::Release);
            })
            .map_err(|_| failure("Could not start the Hoppi session."))?;
        *current = Some(Session {
            bank: bank.id.clone(),
            url: url.clone(),
            active,
        });
        Ok(url)
    }
}

fn serve(
    mut stream: TcpStream,
    host: &str,
    token: &str,
    bank: &Bank,
    visible: &mut BTreeSet<String>,
) -> std::io::Result<bool> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(4)))?;
    let mut buffer = BufReader::new((&stream).take(8192));
    let mut first = String::new();
    buffer.read_line(&mut first)?;
    let method = first.split_whitespace().next();
    let route = first.split_whitespace().nth(1);
    let mut valid_host = false;
    let mut authorized = false;
    let mut safe = true;
    let begin = Instant::now();
    loop {
        let mut line = String::new();
        if buffer.read_line(&mut line)? == 0 || begin.elapsed().as_secs() >= 3 {
            return Ok(false);
        }
        if line.trim().is_empty() {
            break;
        }
        let Some((key, value)) = line.trim_end().split_once(':') else {
            return Ok(false);
        };
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "host" => valid_host = value == host,
            "origin" => safe &= value == format!("http://{host}"),
            "sec-fetch-site" => safe &= matches!(value, "same-origin" | "none"),
            "authorization" => authorized = value.strip_prefix("Bearer ") == Some(token),
            _ => {}
        }
    }
    let mut used = false;
    let (status, mime, body) = match (method, route) {
        _ if !valid_host || !safe => (
            "403 Forbidden",
            "text/plain",
            "Open this page from OPPi.".into(),
        ),
        (Some("GET"), Some("/")) => (
            "200 OK",
            "text/html",
            include_str!("hoppi.html").to_string(),
        ),
        (Some("GET"), Some("/hoppi.css")) => {
            ("200 OK", "text/css", include_str!("hoppi.css").to_string())
        }
        (Some("GET"), Some("/space.js")) => (
            "200 OK",
            "text/javascript",
            include_str!("space.js").to_string(),
        ),
        (Some("GET"), Some("/hoppi.js")) => (
            "200 OK",
            "text/javascript",
            include_str!("hoppi.js").to_string(),
        ),
        (Some("GET"), Some("/snapshot")) if authorized => {
            used = true;
            match bank.snapshot() {
                Ok(data) => {
                    *visible = data["nodes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|row| row["recordId"].as_str().map(str::to_owned))
                        .collect();
                    ("200 OK", "application/json", data.to_string())
                }
                Err(error) => (
                    "502 Bad Gateway",
                    "application/json",
                    json!({"message":error.message}).to_string(),
                ),
            }
        }
        // Only fetch a source from the current snapshot. Never accept a path
        // from the page or send Hindsight credentials to the browser.
        (Some("GET"), Some(path)) if authorized && path.starts_with("/source/") => {
            let id = &path["/source/".len()..];
            let missing = (
                "404 Not Found",
                "text/plain",
                "Refresh the map to see current notes.".to_string(),
            );
            if !visible.contains(id) {
                missing
            } else {
                used = true;
                match bank.require_record(id) {
                    Ok(note) if records::active(&note) => {
                        ("200 OK", "application/json", note.to_string())
                    }
                    Err(error) if error.category == RuntimeErrorCategory::Unavailable => (
                        "502 Bad Gateway",
                        "text/plain",
                        "Could not fetch the complete note.".to_string(),
                    ),
                    _ => missing,
                }
            }
        }
        (Some("GET"), Some(path))
            if !authorized && (path == "/snapshot" || path.starts_with("/source/")) =>
        {
            (
                "401 Unauthorized",
                "text/plain",
                "Run /memory dashboard in OPPi.".into(),
            )
        }
        _ => ("404 Not Found", "text/plain", "Not found".into()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {mime}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src data:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'\r\n\r\n{body}",
        body.len()
    )?;
    Ok(used)
}
