// Validated priority byte ranges feed decoder seeks while the sequential cache download continues.

pub(crate) mod resume;

use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::OmniError;
use folia_core::{Download, ReadRequest};
use reqwest::header::{ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_ENCODING, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};

const RANGE_BYTES: u64 = 256 * 1024;

#[derive(Clone)]
pub(crate) struct RangeResource {
    http: reqwest::Client,
    url: reqwest::Url,
    validator: reqwest::header::HeaderValue,
    total: u64,
}

impl RangeResource {
    pub(crate) fn from_response(http: reqwest::Client, response: &reqwest::Response) -> Option<Self> {
        let total = response.content_length().filter(|length| *length > 0)?;
        let validator = response.headers().get(ETAG)?.clone();
        let tag = validator.to_str().ok()?.strip_prefix('"')?.strip_suffix('"')?;
        if response.status() != reqwest::StatusCode::OK || !identity_encoded(response)
            || response.headers().get_all(ETAG).iter().count() != 1
            || response.headers().contains_key(CONTENT_RANGE)
            || response.headers().get_all(ACCEPT_RANGES).iter().any(|value| {
                value.to_str().is_ok_and(|list| list.split(',').any(|item| item.trim().eq_ignore_ascii_case("none")))
            })
            || tag.contains('"') {
            return None;
        }
        Some(Self { http, url: response.url().clone(), validator, total })
    }

    pub(crate) fn request(&self, start: u64, end: u64) -> reqwest::RequestBuilder {
        self.http.get(self.url.clone())
            .header(ACCEPT_ENCODING, "identity")
            .header(RANGE, format!("bytes={start}-{end}"))
            .header(IF_RANGE, self.validator.clone())
    }

    pub(crate) fn validate(&self, response: &reqwest::Response, start: u64, end: u64) -> Option<u64> {
        if response.status() != reqwest::StatusCode::PARTIAL_CONTENT || response.url() != &self.url
            || response.headers().get(ETAG) != Some(&self.validator) || !identity_encoded(response)
            || response.headers().get_all(ETAG).iter().count() != 1
            || response.headers().get_all(CONTENT_RANGE).iter().count() != 1 {
            return None;
        }
        let (from, to, total) = content_range(response.headers().get(CONTENT_RANGE)?.to_str().ok()?)?;
        if from != start || to < from || to > end || total != self.total || to >= total {
            return None;
        }
        if response.content_length().is_some_and(|length| length != to - from + 1) {
            return None;
        }
        Some(to)
    }

    pub(crate) async fn resume(&self, start: u64, header_timeout: Duration) -> Result<Option<reqwest::Response>, OmniError> {
        if start >= self.total {
            return Ok(None);
        }
        let end = self.total - 1;
        let response = tokio::time::timeout(header_timeout, self.request(start, end).send()).await
            .map_err(|_| OmniError::Response("audio reconnect response timed out".into()))?
            .map_err(|err| OmniError::Http(err.without_url()))?;
        let status = response.status();
        if status.is_server_error() || matches!(status, reqwest::StatusCode::TOO_MANY_REQUESTS | reqwest::StatusCode::REQUEST_TIMEOUT) {
            return Err(OmniError::Response(format!("audio reconnect returned HTTP {status}")));
        }
        Ok((self.validate(&response, start, end) == Some(end)).then_some(response))
    }

    pub(crate) fn start(self, path: PathBuf, download: Download) -> tokio::task::JoinHandle<()> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        download.request_ranges(sender);
        let source = Source { resource: self, path, download };
        tokio::spawn(source.run(receiver))
    }
}

fn identity_encoded(response: &reqwest::Response) -> bool {
    response.headers().get_all(CONTENT_ENCODING).iter()
        .all(|encoding| encoding.as_bytes().eq_ignore_ascii_case(b"identity"))
}

struct Source {
    resource: RangeResource,
    path: PathBuf,
    download: Download,
}

impl Source {
    async fn run(self, requests: Receiver<ReadRequest>) {
        loop {
            let request = match requests.try_recv() {
                Ok(request) => request,
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {
                    if self.download.progress().1 {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    continue;
                }
            };
            if request.offset >= self.resource.total || request.cancelled.load(Ordering::Acquire) {
                continue;
            }
            let result = tokio::select! {
                result = self.fetch(request.offset) => result,
                () = cancelled(&request) => continue,
            };
            match result {
                Ok(true) => {}
                Ok(false) => {
                    self.download.disable_ranges();
                    tracing::debug!("audio source does not provide matching ranges; keeping sequential download");
                    return;
                }
                Err(err) => {
                    self.download.disable_ranges();
                    tracing::warn!(
                        error = &err as &dyn std::error::Error,
                        "audio range unavailable; keeping sequential download"
                    );
                    return;
                }
            }
        }
    }

    async fn fetch(&self, start: u64) -> Result<bool, OmniError> {
        let began = Instant::now();
        let end = start.saturating_add(RANGE_BYTES).min(self.resource.total) - 1;
        let mut response = self.resource.request(start, end)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|err| OmniError::Http(err.without_url()))?;
        let Some(to) = self.resource.validate(&response, start, end) else { return Ok(false); };
        let count = (to - start + 1) as usize;
        let mut data = Vec::with_capacity(count);
        while let Some(chunk) = response.chunk().await.map_err(|err| OmniError::Http(err.without_url()))? {
            if chunk.len() > count - data.len() {
                return Ok(false);
            }
            data.extend_from_slice(&chunk);
        }
        if data.len() != count {
            return Ok(false);
        }
        let io_err = |source| OmniError::Io { path: self.path.clone(), source };
        let mut file = OpenOptions::new().write(true).open(&self.path).map_err(io_err)?;
        file.seek(SeekFrom::Start(start)).map_err(io_err)?;
        file.write_all(&data).map_err(io_err)?;
        self.download.publish_range(start, to + 1);
        tracing::debug!(
            offset = start,
            bytes = count,
            total = self.resource.total,
            elapsed_ms = began.elapsed().as_secs_f64() * 1000.0,
            "audio seek range ready"
        );
        Ok(true)
    }
}

async fn cancelled(request: &ReadRequest) {
    while !request.cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn content_range(value: &str) -> Option<(u64, u64, u64)> {
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?, total.parse().ok()?))
}
