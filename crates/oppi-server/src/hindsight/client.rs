//! Hindsight v1 REST. Secrets stay in the HTTP client. Never propagate the
//! original URL, transport error, request body or a service error body to logs.
use super::*;
use std::io::Read;
use std::time::{Duration, Instant};
use url::{Host, Url};

#[derive(Clone)]
pub(super) struct Client {
    base: Url,
    key: Option<String>,
    http: ureq::Agent,
    pub(super) server_defaults: bool,
    pub(super) local: bool,
    deadline: Option<Instant>,
}

fn endpoint(raw: &str) -> Result<(Url, bool)> {
    let invalid = || {
        failure(
            "Use a Hindsight HTTPS URL, or HTTP on localhost. Supply credentials only through OPPI_HINDSIGHT_API_KEY.",
        )
    };
    let mut url = Url::parse(raw.trim()).map_err(|_| invalid())?;
    let local = match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => return Err(invalid()),
    };
    if (!local || url.scheme() != "http") && url.scheme() != "https"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    let path = url.path().trim_end_matches('/').to_owned();
    if path.ends_with("/v1/default/banks") {
        return Err(failure(
            "Point OPPI_HINDSIGHT_URL at the API base, without /v1/default/banks.",
        ));
    }
    url.set_path(&format!("{path}/"));
    Ok((url, local))
}

impl Client {
    pub(super) fn from_env() -> Result<Self> {
        let raw = std::env::var("OPPI_HINDSIGHT_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:8888".into());
        let (base, local) = endpoint(&raw)?;
        let key = std::env::var("OPPI_HINDSIGHT_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
        if key
            .as_ref()
            .is_some_and(|s| !s.bytes().all(|c| c.is_ascii_graphic()))
        {
            return Err(failure(
                "Check OPPI_HINDSIGHT_API_KEY for spaces or unexpected characters.",
            ));
        }
        let server_defaults = match std::env::var("OPPI_HINDSIGHT_MODE")
            .unwrap_or_default()
            .as_str()
        {
            "" | "chunks" => false,
            "server" => true,
            _ => return Err(failure("Set OPPI_HINDSIGHT_MODE to chunks or server.")),
        };
        let http = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(if local {
                Duration::from_millis(700)
            } else {
                Duration::from_secs(3)
            })
            .timeout_read(Duration::from_secs(20))
            .timeout_write(Duration::from_secs(10))
            .build();
        Ok(Self {
            base,
            key,
            http,
            server_defaults,
            local,
            deadline: None,
        })
    }

    /// Some hosted installations only expose the bank endpoints. Version
    /// reporting is best effort, and never forwards feature flags or errors.
    pub(super) fn api_version(&self) -> Option<String> {
        let url = self.base.join("version").ok()?;
        let mut req = self
            .http
            .get(url.as_str())
            .set("Accept", "application/json")
            .timeout(Duration::from_millis(if self.local { 500 } else { 1200 }));
        if let Some(key) = &self.key {
            req = req.set("Authorization", &format!("Bearer {key}"));
        }
        let response = req.call().ok()?;
        if response.status() != 200 {
            return None;
        }
        let body: Value = serde_json::from_reader(response.into_reader().take(16384)).ok()?;
        let value = body.get("api_version")?.as_str()?;
        (value.len() <= 17
            && value.split('.').count() == 3
            && value
                .split('.')
                .all(|part| part.parse::<u16>().is_ok_and(|n| n.to_string() == part)))
        .then(|| value.to_owned())
    }

    pub(super) fn limit_automatic(&mut self, capture: bool) {
        // A cloned client gets a deadline for this operation. Limit the initial
        // reachability check separately from a cold semantic search.
        let millis = match (capture, self.local) {
            (false, true) => 2100,
            (false, false) => 2800,
            (true, true) => 4500,
            (true, false) => 5500,
        };
        self.deadline = Some(Instant::now() + Duration::from_millis(millis));
    }

    pub(super) fn ready_for_search(&mut self) {
        if self.deadline.is_some() {
            self.deadline = Some(Instant::now() + Duration::from_secs(5));
        }
    }

    pub(super) fn request(
        &self,
        bank: &str,
        method: &str,
        route: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Option<Value>> {
        let mut url = self.base.clone();
        {
            let mut path = url
                .path_segments_mut()
                .map_err(|_| failure("Invalid Hindsight endpoint."))?;
            path.pop_if_empty().extend(["v1", "default", "banks", bank]);
            path.extend(route.split('/').filter(|s| !s.is_empty()));
        }
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        let timeout = if let Some(deadline) = self.deadline {
            deadline.checked_duration_since(Instant::now()).filter(|d|*d>=Duration::from_millis(5))
               .ok_or_else(||failure("Hindsight took too long. Continuing without automatic memory. Check /memory setup."))?
        } else {
            Duration::from_secs(match route {
                "memories" if self.server_defaults => 60,
                "memories" => 30,
                "memories/recall" | "graph" => 12,
                _ => 7,
            })
        };
        let mut request = self
            .http
            .request(method, url.as_str())
            .set("Accept", "application/json")
            .timeout(timeout);
        if let Some(key) = &self.key {
            request = request.set("Authorization", &format!("Bearer {key}"));
        }
        let result = if let Some(value) = body {
            request.send_json(value)
        } else {
            request.call()
        };
        let response = match result {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response,
            Err(_) => {
                return Err(failure(
                    "Hindsight is unreachable. Check the service and OPPI_HINDSIGHT_URL with /memory setup.",
                ));
            }
        };
        match response.status() {
            204 => return Ok(Some(json!({"success":true}))),
            200..=299 => {}
            300..=399 => {
                return Err(failure(
                    "Hindsight returned a redirect. Configure the final endpoint directly.",
                ));
            }
            401 | 403 => {
                return Err(failure(
                    "Hindsight authentication failed. Check OPPI_HINDSIGHT_API_KEY and bank access.",
                ));
            }
            404 if method == "GET" => {
                let mut bytes = Vec::new();
                let _ = response.into_reader().take(4096).read_to_end(&mut bytes);
                let error = serde_json::from_slice::<Value>(&bytes).unwrap_or_default();
                let detail = error["detail"]
                    .as_str()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if (detail.contains("bank") || detail.contains("document"))
                    && detail.contains("not found")
                {
                    return Ok(None);
                }
                return Err(failure(
                    "Hindsight returned 404 for this API route. Check the endpoint and API version.",
                ));
            }
            429 => return Err(failure("Hindsight is busy. Try again shortly.")),
            status => {
                return Err(failure(&format!(
                    "Hindsight returned HTTP {status} for this operation. Check the server configuration."
                )));
            }
        }
        const MAX: u64 = 8 * 1024 * 1024;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(MAX + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| failure("Incomplete Hindsight response."))?;
        if bytes.len() as u64 > MAX {
            return Err(failure(
                "Hindsight response exceeded 8 MiB. Narrow the request.",
            ));
        }
        let payload: Value = serde_json::from_slice(&bytes).map_err(|_| {
            failure("Expected JSON from Hindsight. Check the API port, usually 8888.")
        })?;
        if !payload.is_object() || payload["success"] == false {
            return Err(failure("Hindsight could not complete this operation."));
        }
        Ok(Some(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_transport_and_keeps_keys_out_of_urls() {
        for value in [
            "http://localhost:8888",
            "http://[::1]:8888",
            "http://127.0.0.1:8888/",
            "https://api.example.invalid/prefix",
        ] {
            assert!(endpoint(value).is_ok(), "{value}");
        }
        for value in [
            "http://localhost.invalid",
            "http://localhost@evil.invalid",
            "file:///tmp/file",
            "https://foo@example.invalid",
            "https://example.invalid/?access=hi",
            "http://0.0.0.0:8888",
            "https://api.example.invalid#fragment",
        ] {
            assert!(endpoint(value).is_err(), "{value}");
        }
    }
}
