//! Cache writers own private files until a complete response is published.
use super::*;
use crate::audio_ranges::resume::Reply;
use std::path::Path;

struct Pending(PathBuf);

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

impl Pending {
    fn create(dir: &Path, name: &str) -> std::io::Result<(Self, File)> {
        loop {
            let id = NEXT_PARTIAL_ID.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("{name}.{}.{id}.part", std::process::id()));
            match File::create_new(&path) {
                Ok(file) => return Ok((Self(path), file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }

    fn release(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }
}

pub(super) struct Incoming {
    pub response: reqwest::Response,
    pub partial: PathBuf,
    pub writer: File,
    pub reader: File,
    pub resource: Option<RangeResource>,
    pub restored: u64,
    pub total: Option<u64>,
}

impl Incoming {
    pub(super) async fn open(
        http: &reqwest::Client,
        key: &str,
        name: &str,
        source: &AudioSource,
        path: &Path,
        prefix: Option<&AudioPrefix>,
        deadline: tokio::time::Instant,
    ) -> Result<Self, OmniError> {
        let dir = path.parent().expect("audio cache directory");
        let io_err = |source| OmniError::Io { path: path.to_owned(), source };
        let mut replace = None;
        if let Some(prefix) = prefix
            && let Some(resource) = prefix.resource(http, key, source)
        {
            let staged = {
                let root = dir.to_owned();
                let name = name.to_owned();
                let prefix = prefix.clone();
                tokio::task::spawn_blocking(move || {
                    let (temp, mut writer) = Pending::create(&root, &name).ok()?;
                    prefix.import(&mut writer).ok()?.then_some((temp, writer))
                })
                .await
                .ok()
                .flatten()
            };
            if let Some((pending, writer)) = staged {
                match prefix.request(resource, RECONNECT_HEADER_TIMEOUT).await {
                    Some(Reply::Append(response, resource)) => {
                        let reader = File::open(&pending.0).map_err(io_err)?;
                        return Ok(Self {
                            response,
                            reader,
                            writer,
                            partial: pending.release(),
                            resource: Some(resource),
                            restored: prefix.bytes,
                            total: Some(prefix.entity.total()),
                        });
                    }
                    Some(Reply::Replace(response)) => replace = Some(response),
                    None => {}
                }
            }
        }
        let response = match replace {
            Some(response) => response,
            None => tokio::time::timeout_at(
                deadline,
                http.get(&source.url).header(reqwest::header::ACCEPT_ENCODING, "identity").send(),
            )
            .await
            .map_err(|_| OmniError::AudioTimeout("response headers"))?
            .and_then(reqwest::Response::error_for_status)
            .map_err(|err| OmniError::Http(err.without_url()))?,
        };
        if response.status() != reqwest::StatusCode::OK
            || response.headers().contains_key(reqwest::header::CONTENT_RANGE)
        {
            return Err(OmniError::Response("audio server returned an unsolicited partial response".into()));
        }
        let (pending, writer) = Pending::create(dir, name).map_err(io_err)?;
        let reader = File::open(&pending.0).map_err(io_err)?;
        Ok(Self {
            total: response.content_length(),
            resource: RangeResource::from_response(http.clone(), &response),
            response,
            reader,
            writer,
            partial: pending.release(),
            restored: 0,
        })
    }
}
