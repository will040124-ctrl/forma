//! An explicit offline job can import a verified contiguous prefix. Never
//! persist a signed media URL or send a validator to a different resource.
use super::{RangeResource, identity_encoded};
use crate::AudioSource;
use reqwest::header::{CONTENT_RANGE, HeaderValue};
use reqwest::{Client, Response, StatusCode, Url};
use ring::digest::{self, SHA256};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioEntity {
    key: [u8; 32],
    tag: String,
    total: u64,
}

/// The path is supplied by the host, never deserialized from the checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioPrefix {
    pub entity: AudioEntity,
    pub file: PathBuf,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

fn strong(tag: &str) -> bool {
    tag.len() <= 514
        && tag
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b == 0x21 || (0x23..=0x7e).contains(&b)))
}

fn key(cache_key: &str, source: &AudioSource, url: &Url) -> [u8; 32] {
    // Short-lived query signatures may rotate between resolutions. The audio
    // key also includes the provider, song, custom source and requested level.
    let mut input = digest::Context::new(&SHA256);
    for value in [cache_key, &source.extension, source.level.id(), &url.origin().ascii_serialization(), url.path()] {
        input.update(value.as_bytes());
        input.update(&[0]);
    }
    input.finish().as_ref().try_into().unwrap()
}

impl AudioEntity {
    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn valid(&self) -> bool {
        strong(&self.tag) && self.total > 0
    }

    pub(crate) fn identify(cache_key: &str, source: &AudioSource, resource: &RangeResource) -> Option<Self> {
        let url = Url::parse(&source.url).ok()?;
        let tag = resource.validator.to_str().ok()?;
        if source.preview || !strong(tag) || url != resource.url {
            return None;
        }
        Some(Self { key: key(cache_key, source, &url), tag: tag.to_owned(), total: resource.total })
    }
}

pub(crate) enum Reply {
    Append(Response, RangeResource),
    Replace(Response),
}

impl AudioPrefix {
    pub(crate) fn resource(&self, http: &Client, cache_key: &str, source: &AudioSource) -> Option<RangeResource> {
        let url = Url::parse(&source.url).ok()?;
        if source.preview
            || self.bytes == 0
            || self.bytes >= self.entity.total
            || !self.entity.valid()
            || self.entity.key != key(cache_key, source, &url)
        {
            return None;
        }
        Some(RangeResource {
            http: http.clone(),
            url,
            validator: HeaderValue::from_str(&self.entity.tag).ok()?,
            total: self.entity.total,
        })
    }

    // Hash the exact bytes copied, not a prior view of the file. Only the recorded
    // high water mark is eligible, never the sparse file size from a seek.
    pub(crate) fn import(&self, writer: &mut File) -> io::Result<bool> {
        if !self.file.symlink_metadata()?.is_file() {
            return Ok(false);
        }
        let src = File::open(&self.file)?;
        if src.metadata()?.len() < self.bytes {
            return Ok(false);
        }
        let mut src = src.take(self.bytes);
        let mut hash = digest::Context::new(&SHA256);
        let mut buf = vec![0u8; 128 * 1024];
        while src.limit() != 0 {
            let n = src.read(&mut buf)?;
            if n == 0 {
                return Ok(false);
            }
            hash.update(&buf[..n]);
            writer.write_all(&buf[..n])?;
        }
        Ok(hash.finish().as_ref() == self.sha256)
    }

    pub(crate) async fn request(&self, resource: RangeResource, timeout: Duration) -> Option<Reply> {
        let end = resource.total - 1;
        let response = tokio::time::timeout(timeout, resource.request(self.bytes, end).send()).await.ok()?.ok()?;
        match response.status() {
            StatusCode::PARTIAL_CONTENT if resource.validate(&response, self.bytes, end) == Some(end) => {
                Some(Reply::Append(response, resource))
            }
            // If-Range mismatch or a server without range support. Reuse its
            // complete representation, without appending any of the old prefix.
            StatusCode::OK if !response.headers().contains_key(CONTENT_RANGE) && identity_encoded(&response) => {
                Some(Reply::Replace(response))
            }
            _ => None,
        }
    }
}
