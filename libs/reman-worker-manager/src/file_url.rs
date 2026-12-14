use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub struct FileUrl;

impl FileUrl {
    const SCHEME: &str = "file://";

    pub fn is_file_url(url: &str) -> bool {
        url.get(..Self::SCHEME.len())
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case(Self::SCHEME))
    }

    /// The URL's host must be empty or `localhost`.
    pub fn to_path(url: &str) -> Result<PathBuf> {
        let Some(address) = url
            .get(Self::SCHEME.len()..)
            .filter(|_| Self::is_file_url(url))
        else {
            bail!("`{url}` is not a file:// URL");
        };
        let path = match address.strip_prefix("localhost") {
            Some(path) => path,
            None => address,
        };

        if !path.starts_with('/') {
            bail!("`{url}` names another host; a file:// URL names a file of this machine");
        }

        let path = Self::decode(path).with_context(|| format!("`{url}` has an invalid escape"))?;
        let is_drive_path = path.len() >= 3
            && path.as_bytes()[2] == b':'
            && path.as_bytes()[1].is_ascii_alphabetic();

        Ok(if cfg!(windows) && is_drive_path {
            PathBuf::from(&path[1..])
        } else {
            PathBuf::from(path)
        })
    }

    pub fn from_path(path: &Path) -> Result<String> {
        let path = std::path::absolute(path)?;
        let text = path
            .to_str()
            .with_context(|| format!("{} is no UTF-8", path.display()))?
            .replace('\\', "/");
        let text = if text.starts_with('/') {
            text
        } else {
            format!("/{text}")
        };

        Ok(format!("{}{}", Self::SCHEME, Self::encode(&text)))
    }

    fn encode(path: &str) -> String {
        path.bytes()
            .map(|byte| match byte {
                b'A'..=b'Z'
                | b'a'..=b'z'
                | b'0'..=b'9'
                | b'-'
                | b'.'
                | b'_'
                | b'~'
                | b'/'
                | b':' => (byte as char).to_string(),
                byte => format!("%{byte:02X}"),
            })
            .collect()
    }

    fn decode(path: &str) -> Result<String> {
        let bytes = path.as_bytes();
        let mut plain_bytes = Vec::with_capacity(bytes.len());
        let mut index = 0;

        while index < bytes.len() {
            if bytes[index] == b'%' {
                let hex = path
                    .get(index + 1..index + 3)
                    .context("a truncated escape")?;

                plain_bytes.push(u8::from_str_radix(hex, 16)?);
                index += 3;
            } else {
                plain_bytes.push(bytes[index]);
                index += 1;
            }
        }

        Ok(String::from_utf8(plain_bytes)?)
    }
}
