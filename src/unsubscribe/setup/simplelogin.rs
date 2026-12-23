//! Reads forwarding records from SimpleLogin.
//!
//! A SimpleLogin API key can also change and delete aliases, so this client can
//! only be asked for a `Read`. Every `Read` is a GET of the alias list, and no
//! other request exists here. See
//! <https://github.com/simple-login/app/blob/master/docs/api.md>.
use super::{Listing, ReadFailure};
use crate::{acquisition::SecretValue, unsubscribe::one_click::Network};
use serde::Deserialize;
use std::{
    io::{Read as _, Write},
    net::SocketAddr,
    time::Duration,
};
use zeroize::Zeroizing;

const HOST: &str = "app.simplelogin.io";
const REPLY_LIMIT: u64 = 4 * 1024 * 1024;
/// SimpleLogin lists 20 aliases per page and allows 50 pages per minute.
const PAGES: u32 = 500;
const PAGES_AT_ONCE: u32 = 45;
const PAUSE: Duration = Duration::from_millis(1500);

/// Everything Mailroom may ask SimpleLogin.
enum Read {
    /// One page of aliases with the mailboxes each forwards to.
    Aliases { page: u32 },
}
impl Read {
    fn path(&self) -> String {
        match self {
            Self::Aliases { page } => format!("/api/v2/aliases?page_id={page}"),
        }
    }
}

#[derive(Deserialize)]
struct Page {
    aliases: Vec<Alias>,
}
#[derive(Deserialize)]
struct Alias {
    email: String,
    enabled: bool,
    mailboxes: Vec<Mailbox>,
}
#[derive(Deserialize)]
struct Mailbox {
    email: String,
}

/// A client that can read where aliases forward and nothing else.
pub(crate) struct ForwardingReader<'a> {
    pub network: &'a dyn Network,
    pub tls: native_tls::TlsConnector,
    pub timeout: Duration,
}
impl ForwardingReader<'_> {
    /// Every alias of the key's account and where it forwards now.
    pub(crate) fn listing(&self, key: &SecretValue) -> Result<Listing, ReadFailure> {
        let mut listing = Listing::new();
        for page in 0..PAGES {
            if page >= PAGES_AT_ONCE {
                std::thread::sleep(PAUSE);
            }
            let body = self.get(&Read::Aliases { page }, key)?;
            let Page { aliases } =
                serde_json::from_slice(&body).map_err(|_| ReadFailure::Unreachable)?;
            if aliases.is_empty() {
                return Ok(listing);
            }
            for alias in aliases {
                let mut forwards_to: Vec<_> = alias
                    .mailboxes
                    .into_iter()
                    .filter(|_| alias.enabled)
                    .map(|m| m.email.to_lowercase())
                    .collect();
                forwards_to.sort();
                listing.insert(alias.email.to_lowercase(), forwards_to);
            }
        }
        Err(ReadFailure::Unreachable)
    }

    /// The body of a 200 answer. The key travels in one wiped buffer.
    fn get(&self, read: &Read, key: &SecretValue) -> Result<Vec<u8>, ReadFailure> {
        // A key with other bytes could add a header line. No real key has them.
        if key.bytes().is_empty() || !key.bytes().iter().all(u8::is_ascii_graphic) {
            return Err(ReadFailure::KeyRefused);
        }
        let head = format!(
            "GET {} HTTP/1.1\r\nHost: {HOST}\r\nAccept: application/json\r\nUser-Agent: mail-client\r\nConnection: close\r\nAuthentication: ",
            read.path()
        );
        let mut request = Zeroizing::new(Vec::with_capacity(head.len() + key.bytes().len() + 4));
        for part in [head.as_bytes(), key.bytes(), b"\r\n\r\n"] {
            request.extend_from_slice(part);
        }
        self.exchange(&request)
            .ok_or(ReadFailure::Unreachable)
            .and_then(|(code, body)| match code {
                200 => Ok(body),
                401 | 403 => Err(ReadFailure::KeyRefused),
                _ => Err(ReadFailure::Unreachable),
            })
    }
    /// One request over a new connection whose certificate names `HOST`.
    fn exchange(&self, request: &[u8]) -> Option<(u16, Vec<u8>)> {
        let address = *self.network.resolve(HOST).ok()?.first()?;
        let tcp = self
            .network
            .dial(SocketAddr::new(address, 443), self.timeout)
            .ok()?;
        tcp.set_read_timeout(Some(self.timeout)).ok()?;
        tcp.set_write_timeout(Some(self.timeout)).ok()?;
        let mut stream = self.tls.connect(HOST, tcp).ok()?;
        stream.write_all(request).ok()?;
        stream.flush().ok()?;
        let mut reply = Vec::new();
        // Some servers close without a TLS goodbye. A cut answer fails to parse below.
        let _ = stream.take(REPLY_LIMIT).read_to_end(&mut reply);
        answer(&reply)
    }
}

/// The status and body of one HTTP/1.1 answer that ended with its connection.
fn answer(reply: &[u8]) -> Option<(u16, Vec<u8>)> {
    let end = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&reply[..end])
        .ok()?
        .to_ascii_lowercase();
    let mut lines = head.split("\r\n");
    let code = lines
        .next()?
        .strip_prefix("http/1.1 ")?
        .get(..3)?
        .parse()
        .ok()?;
    let body = &reply[end + 4..];
    let chunked = lines.any(|l| {
        l.strip_prefix("transfer-encoding:")
            .is_some_and(|v| v.trim() == "chunked")
    });
    Some((code, if chunked { unchunk(body)? } else { body.into() }))
}
fn unchunk(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line = body.windows(2).position(|w| w == b"\r\n")?;
        let size = std::str::from_utf8(&body[..line]).ok()?;
        let size = usize::from_str_radix(size.split(';').next()?.trim(), 16).ok()?;
        body = &body[line + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(body.get(..size)?);
        body = body.get(size.checked_add(2)?..)?;
    }
}
