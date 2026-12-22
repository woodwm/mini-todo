// Desktop OAuth. Both login and token refresh are blocking calls for worker threads.
// Keep grants in memory and never propagate response bodies, URLs or codes into UI errors.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{blocking::Client, redirect::Policy};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provider {
    Google,
    Microsoft,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Google => "Google Calendar",
            Self::Microsoft => "Outlook / Microsoft 365",
        }
    }

    fn client_id(self) -> Result<String, String> {
        let (key, built_in) = match self {
            Self::Google => (
                "BEARING_GOOGLE_CLIENT_ID",
                option_env!("BEARING_GOOGLE_CLIENT_ID"),
            ),
            Self::Microsoft => (
                "BEARING_MICROSOFT_CLIENT_ID",
                option_env!("BEARING_MICROSOFT_CLIENT_ID"),
            ),
        };
        std::env::var(key)
            .ok()
            .or_else(|| built_in.map(String::from))
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| format!("Set {key} and restart Bearing to connect {}.", self.label()))
    }

    fn authorize(self, client_id: &str, redirect: &str, state: &str, verifier: &str) -> String {
        let (endpoint, scope, prompt) = match self {
            Self::Google => (
                "https://accounts.google.com/o/oauth2/v2/auth",
                "https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly",
                "select_account consent",
            ),
            Self::Microsoft => (
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                "offline_access https://graph.microsoft.com/Calendars.ReadBasic",
                "select_account",
            ),
        };
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
        let mut url = Url::parse(endpoint).expect("fixed OAuth URL");
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", client_id),
            ("redirect_uri", redirect),
            ("scope", scope),
            ("state", state),
            ("prompt", prompt),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        if self == Self::Google {
            url.query_pairs_mut().append_pair("access_type", "offline");
        }
        url.into()
    }

    fn exchange(self, id: &str, grant: &[(&str, &str)]) -> Result<Tokens, String> {
        let endpoint = match self {
            Self::Google => "https://oauth2.googleapis.com/token",
            Self::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        };
        let mut params = grant.to_vec();
        params.push(("client_id", id));
        let secret;
        if self == Self::Google
            && let Ok(value) = std::env::var("BEARING_GOOGLE_CLIENT_SECRET")
        {
            secret = value;
            params.push(("client_secret", &secret));
        }
        let response = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .and_then(|client| client.post(endpoint).form(&params).send())
            .map_err(|_| "Cannot reach the sign-in service. Check your network and retry.")?;
        if !response.status().is_success() {
            return Err(format!(
                "{} declined the sign-in. Check the app registration and reconnect.",
                self.label()
            ));
        }
        let invalid = "Invalid sign-in response. Reconnect your calendar.";
        let issued: Issued =
            serde_json::from_reader(response.take(128 * 1024)).map_err(|_| invalid)?;
        if issued.access_token.is_empty()
            || !issued.token_type.eq_ignore_ascii_case("bearer")
            || issued.expires_in == 0
        {
            return Err(invalid.into());
        }
        Ok(Tokens {
            access: issued.access_token,
            refresh: issued.refresh_token,
            expires: Instant::now()
                .checked_add(Duration::from_secs(issued.expires_in))
                .ok_or(invalid)?,
        })
    }
}

#[derive(serde::Deserialize)]
struct Issued {
    access_token: String,
    refresh_token: Option<String>,
    token_type: String,
    expires_in: u64,
}

struct Tokens {
    access: String,
    refresh: Option<String>,
    expires: Instant,
}

#[derive(Clone)]
pub struct Account {
    pub provider: Provider,
    client_id: String,
    tokens: Arc<Mutex<Tokens>>,
}

impl Account {
    pub fn token(&self) -> Result<String, String> {
        // Serialize refreshes for providers that rotate refresh tokens.
        let expired = "Calendar session expired. Reconnect your account.";
        let mut tokens = self.tokens.lock().map_err(|_| expired)?;
        if tokens.expires.saturating_duration_since(Instant::now()) <= Duration::from_secs(60) {
            let refresh = tokens.refresh.as_deref().ok_or(expired)?;
            let mut next = self.provider.exchange(
                &self.client_id,
                &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
            )?;
            if next.refresh.is_none() {
                next.refresh = tokens.refresh.take();
            }
            *tokens = next;
        }
        Ok(tokens.access.clone())
    }
}

fn random_value() -> Result<String, String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Cannot start secure sign-in.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn login(
    provider: Provider,
    open: impl FnOnce(String),
    cancelled: &AtomicBool,
) -> Result<Account, String> {
    let client_id = provider.client_id()?;
    let state = random_value()?;
    let verifier = random_value()?;
    let unavailable = "Cannot start the local calendar sign-in listener.";
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| unavailable)?;
    listener.set_nonblocking(true).map_err(|_| unavailable)?;
    let port = listener.local_addr().map_err(|_| unavailable)?.port();
    let host = match provider {
        Provider::Google => format!("127.0.0.1:{port}"),
        Provider::Microsoft => format!("localhost:{port}"),
    };
    let redirect = format!("http://{host}/");
    let stopped = "Calendar sign-in cancelled.";
    if cancelled.load(Ordering::Relaxed) {
        return Err(stopped.into());
    }
    open(provider.authorize(&client_id, &redirect, &state, &verifier));
    let start = Instant::now();
    let code = loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(stopped.into());
        }
        if start.elapsed() >= Duration::from_secs(300) {
            return Err("Calendar sign-in timed out. Please retry.".into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(result) = callback(stream, &host, &state) {
                    break result?;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80))
            }
            Err(_) => return Err(unavailable.into()),
        }
    };
    drop(listener);
    if cancelled.load(Ordering::Relaxed) {
        return Err(stopped.into());
    }
    let tokens = provider.exchange(
        &client_id,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
        ],
    )?;
    Ok(Account {
        provider,
        client_id,
        tokens: Arc::new(Mutex::new(tokens)),
    })
}

// Ignore unrelated requests such as browser preconnects or favicon fetches.
fn callback(mut stream: TcpStream, host: &str, state: &str) -> Option<Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    let start = Instant::now();
    let timeout = Duration::from_secs(2);
    stream.set_write_timeout(Some(timeout)).ok()?;
    let mut buf = [0; 16384];
    let mut n = 0;
    while !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
        stream
            .set_read_timeout(Some(timeout.checked_sub(start.elapsed())?))
            .ok()?;
        let read = stream.read(&mut buf[n..]).ok()?;
        if read == 0 {
            return None;
        }
        n += read;
    }
    let result = parse_callback(std::str::from_utf8(&buf[..n]).ok()?, host, state)?;
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\nReturn to Bearing to check your calendar connection. You can close this tab.");
    Some(result)
}

fn parse_callback(request: &str, host: &str, state: &str) -> Option<Result<String, String>> {
    let mut lines = request.lines();
    let query = lines
        .next()?
        .strip_prefix("GET /?")?
        .split_once(" HTTP/")?
        .0;
    let mut hosts = lines.take_while(|s| !s.is_empty()).filter_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.eq_ignore_ascii_case("host").then_some(v.trim())
    });
    if hosts.next()? != host || hosts.next().is_some() {
        return None;
    }
    let mut received = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "state" if received.is_none() => received = Some(value),
            "code" if code.is_none() => code = Some(value),
            "state" | "code" => return None,
            "error" => denied = true,
            _ => {}
        }
    }
    if received? != state {
        return None;
    }
    if denied {
        return Some(Err(
            "Calendar access was not granted. Try signing in again.".into(),
        ));
    }
    Some(Ok(code.filter(|value| !value.is_empty())?.into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_requires_host_state_and_unambiguous_code() {
        let parse = |q: &str| {
            parse_callback(
                &format!("GET /?{q} HTTP/1.1\r\nHost: localhost:1234\r\n\r\n"),
                "localhost:1234",
                "ok",
            )
        };
        assert_eq!(parse("code=a%2Bb&state=ok"), Some(Ok("a+b".into())));
        assert!(parse("state=ok&error=denied").unwrap().is_err());
        for q in [
            "code=x",
            "state=bad&code=x",
            "state=ok&state=ok&code=x",
            "state=ok&code=x&code=y",
            "state=ok&code=",
        ] {
            assert!(parse(q).is_none());
        }
        assert!(
            parse_callback(
                "GET /?code=x&state=ok HTTP/1.1\r\nHost: unrelated\r\n\r\n",
                "localhost:1234",
                "ok"
            )
            .is_none()
        );
    }

    #[test]
    fn desktop_authorization_uses_pkce_and_read_only_scopes() {
        for provider in [Provider::Google, Provider::Microsoft] {
            let verifier = random_value().unwrap();
            let url =
                Url::parse(&provider.authorize("id", "http://localhost:1234/", "state", &verifier))
                    .unwrap();
            assert!(!url.as_str().contains(&verifier));
            let pairs = url
                .query_pairs()
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(pairs["code_challenge_method"], "S256");
            assert_eq!(pairs["code_challenge"].len(), 43);
            assert!(
                pairs["scope"]
                    .split_whitespace()
                    .all(|s| s.ends_with(".readonly")
                        || s.ends_with(".ReadBasic")
                        || s == "offline_access")
            );
        }
    }
}
