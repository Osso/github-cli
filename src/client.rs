#![cfg_attr(coverage_nightly, coverage(off))]

use anyhow::{Context, Result, bail};
use std::future::Future;
use std::time::Duration;

const API_BASE_URL: &str = "https://api.github.com";
const GET_RETRY_ATTEMPTS: usize = 3;
const GET_RETRY_DELAY: Duration = Duration::from_secs(2);

/// A response with a non-success status.
#[derive(Debug)]
pub struct HttpError {
    pub status: reqwest::StatusCode,
    message: String,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HttpError {}

pub struct Client {
    pub http: reqwest::Client,
    base_url: String,
}

impl Client {
    pub fn new(token: &str) -> Result<Self> {
        Self::with_base_url(token, API_BASE_URL)
    }

    fn with_base_url(token: &str, base_url: &str) -> Result<Self> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {token}").parse()?,
        );
        headers.insert(
            reqwest::header::ACCEPT,
            "application/vnd.github+json".parse()?,
        );
        headers.insert("X-GitHub-Api-Version", "2022-11-28".parse()?);
        headers.insert(reqwest::header::USER_AGENT, "github-cli/0.1.0".parse()?);

        let http = reqwest::Client::builder()
            .default_headers(headers)
            .build()?;

        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(token: &str, base_url: &str) -> Result<Self> {
        Self::with_base_url(token, base_url)
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<reqwest::Response> {
        let url = self.endpoint(path);
        let mut request = self.http.request(method.clone(), &url);
        if let Some(body) = body {
            request = request.json(body);
        }
        let resp = request.send().await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await?;
            let message = format!("{method} {path} failed ({status}): {body}");
            return Err(HttpError { status, message }.into());
        }
        Ok(resp)
    }

    pub async fn get(&self, path: &str) -> Result<serde_json::Value> {
        self.get_with_retry(path, parse_json_response).await
    }

    /// GET a list and every later page it links to. `key` names the array of an
    /// object response; `None` means the response is the array.
    pub async fn get_list(&self, path: &str, key: Option<&str>) -> Result<serde_json::Value> {
        self.get_list_matching(path, key, usize::MAX, |_| true)
            .await
    }

    /// `get_list` that stops once `limit` items accepted by `keep` are collected.
    pub async fn get_list_matching(
        &self,
        path: &str,
        key: Option<&str>,
        limit: usize,
        keep: impl Fn(&serde_json::Value) -> bool,
    ) -> Result<serde_json::Value> {
        let (mut result, mut next) = self.get_with_retry(path, parse_page_response).await?;
        let Some(items) = list_items(&mut result, key) else {
            return Ok(result);
        };
        items.retain(&keep);
        while items.len() < limit {
            let Some(path) = next else { break };
            let (mut page, following) = self.get_with_retry(&path, parse_page_response).await?;
            let more = list_items(&mut page, key)
                .with_context(|| format!("GET {path} returned no list"))?;
            items.extend(more.drain(..).filter(|item| keep(item)));
            next = following;
        }
        items.truncate(limit);
        Ok(result)
    }

    pub async fn post(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        Ok(self
            .send(reqwest::Method::POST, path, Some(body))
            .await?
            .json()
            .await?)
    }

    pub(crate) async fn post_json_redacted(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let url = self.endpoint(path);
        let response = self.http.post(url).json(body).send().await?;
        if !response.status().is_success() {
            bail!("POST {path} failed ({})", response.status());
        }
        Ok(response.json().await?)
    }

    /// POST that expects no response body (e.g. 202 Cancel, 201 Rerun).
    pub async fn post_empty(&self, path: &str) -> Result<()> {
        self.send(reqwest::Method::POST, path, None).await?;
        Ok(())
    }

    /// POST or PATCH where only the response status matters; the body is not read.
    pub async fn write_status(
        &self,
        method: reqwest::Method,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<()> {
        self.send(method, path, Some(body)).await?;
        Ok(())
    }

    pub async fn put(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        let resp = self.send(reqwest::Method::PUT, path, Some(body)).await?;
        let text = resp.text().await?;
        if text.is_empty() {
            Ok(serde_json::json!({}))
        } else {
            Ok(serde_json::from_str(&text)?)
        }
    }

    pub async fn patch(&self, path: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        Ok(self
            .send(reqwest::Method::PATCH, path, Some(body))
            .await?
            .json()
            .await?)
    }

    pub async fn delete(&self, path: &str) -> Result<()> {
        self.send(reqwest::Method::DELETE, path, None).await?;
        Ok(())
    }

    /// GET that follows redirects and returns the raw bytes (for log downloads).
    pub async fn get_bytes(&self, path: &str) -> Result<bytes::Bytes> {
        self.get_with_retry(path, parse_bytes_response).await
    }

    async fn get_with_retry<T, F, Fut>(&self, path: &str, parse_response: F) -> Result<T>
    where
        F: Fn(reqwest::Response) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        retry_transient(
            || async {
                let response = self.send(reqwest::Method::GET, path, None).await?;
                parse_response(response).await
            },
            GET_RETRY_ATTEMPTS,
            GET_RETRY_DELAY,
            is_transient_request_error,
        )
        .await
    }

    pub async fn search_code(
        &self,
        query: &str,
        limit: u32,
        page: u32,
    ) -> Result<serde_json::Value> {
        let q = urlencoding::encode(query);
        let url = format!("https://api.github.com/search/code?q={q}&per_page={limit}&page={page}");
        retry_transient(
            || async {
                let resp = self
                    .http
                    .get(&url)
                    .header(
                        reqwest::header::ACCEPT,
                        "application/vnd.github.text-match+json",
                    )
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    let status = resp.status();
                    let body = resp.text().await?;
                    bail!("GET /search/code failed ({status}): {body}");
                }
                Ok(resp.json().await?)
            },
            GET_RETRY_ATTEMPTS,
            GET_RETRY_DELAY,
            is_transient_request_error,
        )
        .await
    }
}

async fn parse_json_response(response: reqwest::Response) -> Result<serde_json::Value> {
    Ok(response.json().await?)
}

async fn parse_page_response(
    response: reqwest::Response,
) -> Result<(serde_json::Value, Option<String>)> {
    let next = match response.headers().get(reqwest::header::LINK) {
        Some(link) => next_page_path(link.to_str()?)?,
        None => None,
    };
    Ok((response.json().await?, next))
}

/// Path and query of the `rel="next"` link; the host stays the client's own.
fn next_page_path(link: &str) -> Result<Option<String>> {
    let next = link.split(',').find_map(|part| {
        let (url, params) = part.split_once(';')?;
        params
            .contains(r#"rel="next""#)
            .then(|| url.trim().trim_start_matches('<').trim_end_matches('>'))
    });
    let Some(next) = next else {
        return Ok(None);
    };
    let url = reqwest::Url::parse(next)?;
    Ok(Some(match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    }))
}

fn list_items<'a>(
    page: &'a mut serde_json::Value,
    key: Option<&str>,
) -> Option<&'a mut Vec<serde_json::Value>> {
    match key {
        Some(key) => page.get_mut(key)?,
        None => page,
    }
    .as_array_mut()
}

async fn parse_bytes_response(response: reqwest::Response) -> Result<bytes::Bytes> {
    Ok(response.bytes().await?)
}

async fn retry_transient<T, E, F, Fut, ShouldRetry>(
    mut operation: F,
    max_attempts: usize,
    delay: Duration,
    should_retry: ShouldRetry,
) -> std::result::Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::result::Result<T, E>>,
    ShouldRetry: Fn(&E) -> bool,
{
    let mut attempt = 1;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) if attempt < max_attempts && should_retry(&error) => {
                attempt += 1;
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            Err(error) => return Err(error),
        }
    }
}

fn is_transient_request_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<reqwest::Error>()
        .is_some_and(is_transient_reqwest_error)
}

fn is_transient_reqwest_error(error: &reqwest::Error) -> bool {
    error.is_timeout() || error.is_connect() || error.is_request() || error.is_body()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::write_test_fixture::read_request;
    use std::cell::Cell;
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;

    fn spawn_http_fixture(status: &str, body: &str) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let status = status.to_owned();
        let body = body.to_owned();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_request(&mut stream);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        (format!("http://{address}"), server)
    }

    #[tokio::test]
    async fn redacted_json_post_omits_response_body_from_display_and_debug() {
        let canary = "https://curseforge.example/upload?token=response-body-canary";
        let (base_url, server) = spawn_http_fixture(
            "422 Unprocessable Entity",
            &format!(r#"{{"message":"{canary}"}}"#),
        );
        let client = Client::for_test("request-token", &base_url).unwrap();
        let body = serde_json::json!({"config": {"url": "https://curseforge.example?token=submitted-json-canary"}});

        let error = client
            .post_json_redacted("/repos/Osso/SpellMeter/hooks", &body)
            .await
            .unwrap_err();
        server.join().unwrap();

        let display = error.to_string();
        let debug = format!("{error:?}");
        assert!(
            display.contains("POST /repos/Osso/SpellMeter/hooks failed (422 Unprocessable Entity)")
        );
        assert!(!display.contains(canary));
        assert!(!display.contains("submitted-json-canary"));
        assert!(!debug.contains(canary));
        assert!(!debug.contains("submitted-json-canary"));
    }

    #[tokio::test]
    async fn redacted_json_post_preserves_successful_json_parsing() {
        let (base_url, server) = spawn_http_fixture("201 Created", r#"{"id":1234}"#);
        let client = Client::for_test("request-token", &base_url).unwrap();

        let response = client
            .post_json_redacted("/repos/Osso/SpellMeter/hooks", &serde_json::json!({}))
            .await
            .unwrap();
        server.join().unwrap();

        assert_eq!(response["id"], 1234);
    }

    #[tokio::test]
    async fn retry_transient_retries_until_operation_succeeds() {
        let attempts = Cell::new(0);
        let result = retry_transient(
            || async {
                attempts.set(attempts.get() + 1);
                if attempts.get() < 3 {
                    return Err("temporary");
                }
                Ok("done")
            },
            3,
            std::time::Duration::ZERO,
            |error| *error == "temporary",
        )
        .await;

        assert_eq!(result, Ok("done"));
        assert_eq!(attempts.get(), 3);
    }

    #[tokio::test]
    async fn retry_transient_stops_on_non_retryable_error() {
        let attempts = Cell::new(0);
        let result = retry_transient(
            || async {
                attempts.set(attempts.get() + 1);
                Err::<(), _>("permanent")
            },
            3,
            std::time::Duration::ZERO,
            |error| *error == "temporary",
        )
        .await;

        assert_eq!(result, Err("permanent"));
        assert_eq!(attempts.get(), 1);
    }
}
