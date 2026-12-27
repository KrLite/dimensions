use std::{
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    num::NonZeroU64,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use ureq::{Agent, Body, http::Response};
use url::{Url, form_urlencoded};

pub const CLIENT_ID: &str = "a775a992-a0ef-4c07-8779-e5dc309d16fb";
const AUTHORIZE: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const TOKEN: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const SCOPE: &str = "XboxLive.signin offline_access";
const CANCELLED: &str = "Sign-in cancelled.";
const TIMEOUT: &str = "Sign-in timed out. Start again.";
const LISTENER: &str = "Couldn’t receive the sign-in response on localhost. Try again.";
const DECLINED: &str = "Microsoft authorization was declined.";
const REGISTRATION: &str = "Microsoft refused the authorization request. Check the app registration and localhost redirect.";

pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

pub struct Identity {
    pub id: String,
    pub name: String,
    pub token: String,
}

pub fn login(cancel: &AtomicBool) -> Result<Tokens, String> {
    let grant = authorize(cancel, Duration::from_secs(300), |url| {
        webbrowser::open(url).is_ok()
    })?;
    check_cancel(cancel)?;
    let tokens = exchange(Grant::Login(grant));
    check_cancel(cancel)?;
    tokens
}

pub fn refresh(refresh: &str) -> Result<Tokens, String> {
    if refresh.is_empty() {
        return Err("Missing Microsoft refresh token. Sign in again.".into());
    }
    exchange(Grant::Refresh(refresh))
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    Ok(())
}

fn random_value() -> Result<String, String> {
    let mut bytes = [0; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| "Couldn’t generate a secure sign-in request.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

struct Authorization {
    code: String,
    redirect: String,
    verifier: String,
}

fn authorize(
    cancel: &AtomicBool,
    timeout: Duration,
    open: impl FnOnce(&str) -> bool,
) -> Result<Authorization, String> {
    check_cancel(cancel)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| LISTENER)?;
    listener.set_nonblocking(true).map_err(|_| LISTENER)?;
    let port = listener.local_addr().map_err(|_| LISTENER)?.port();
    let host = format!("localhost:{port}");
    let redirect = format!("http://{host}");
    let state = random_value()?;
    let verifier = random_value()?;
    let mut url = Url::parse(AUTHORIZE).expect("valid Microsoft authorization endpoint");
    url.query_pairs_mut().extend_pairs([
        ("client_id", CLIENT_ID),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("redirect_uri", &redirect),
        ("response_mode", "query"),
        ("prompt", "select_account"),
        ("state", &state),
        ("code_challenge", &challenge(&verifier)),
        ("code_challenge_method", "S256"),
    ]);
    let deadline = Instant::now() + timeout;
    if !open(url.as_str()) {
        return Err("Couldn’t open your browser. Check the default browser setting.".into());
    }
    let code = wait_for_code(listener, &host, &state, cancel, deadline)?;
    Ok(Authorization {
        code,
        redirect,
        verifier,
    })
}

struct Connection {
    stream: TcpStream,
    headers: Vec<u8>,
    expires: Instant,
}

fn wait_for_code(
    listener: TcpListener,
    host: &str,
    state: &str,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<String, String> {
    // Browsers can preconnect without sending a request. Never wait on one socket.
    let mut pending = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        check_cancel(cancel)?;
        let now = Instant::now();
        if now >= deadline {
            return Err(TIMEOUT.into());
        }
        while pending.len() < 8 {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(true).map_err(|_| LISTENER)?;
                    pending.push(Connection {
                        stream,
                        headers: Vec::new(),
                        expires: now + Duration::from_secs(5),
                    });
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(LISTENER.into()),
            }
        }
        for i in (0..pending.len()).rev() {
            let conn = &mut pending[i];
            if now >= conn.expires {
                pending.swap_remove(i);
                continue;
            }
            match conn.stream.read(&mut chunk) {
                Ok(n) if n > 0 && conn.headers.len() + n <= 16 * 1024 => {
                    let start = conn.headers.len().saturating_sub(3);
                    conn.headers.extend_from_slice(&chunk[..n]);
                    let Some(end) = conn.headers[start..]
                        .windows(4)
                        .position(|w| w == b"\r\n\r\n")
                    else {
                        continue;
                    };
                    let result = std::str::from_utf8(&conn.headers[..start + end])
                        .ok()
                        .and_then(|headers| callback(headers, host, state));
                    let (status, message) = if result.is_some() {
                        ("200 OK", "Return to Dimensions. You can close this tab.")
                    } else {
                        ("400 Bad Request", "Invalid sign-in request.")
                    };
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
                         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
                         Connection: close\r\nContent-Length: {}\r\n\r\n{message}",
                        message.len()
                    );
                    let _ = conn.stream.write_all(reply.as_bytes());
                    if let Some(outcome) = result {
                        return outcome;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    continue;
                }
                _ => {}
            }
            pending.swap_remove(i);
        }
        thread::sleep(Duration::from_millis(25).min(deadline.saturating_duration_since(now)));
    }
}

// Unrelated requests, including stale callbacks, must not finish the current attempt.
fn callback(headers: &str, host: &str, state: &str) -> Option<Result<String, String>> {
    let mut lines = headers.split("\r\n");
    let (query, version) = lines.next()?.strip_prefix("GET /?")?.split_once(' ')?;
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") || query.contains('#') {
        return None;
    }
    let mut found_host = false;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.is_empty()
            || name.bytes().any(|b| !b.is_ascii_graphic())
            || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
        {
            return None;
        }
        if name.eq_ignore_ascii_case("Host") {
            if found_host || !value.trim_matches([' ', '\t']).eq_ignore_ascii_case(host) {
                return None;
            }
            found_host = true;
        }
    }
    if !found_host {
        return None;
    }
    let bytes = query.as_bytes();
    for (i, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_graphic()
            || (byte == b'%' && !bytes.get(i + 1..i + 3)?.iter().all(u8::is_ascii_hexdigit))
        {
            return None;
        }
    }
    let mut matched = false;
    let mut outcome = None;
    for (key, value) in form_urlencoded::parse(bytes) {
        match key.as_ref() {
            "state" if !matched && value == state => matched = true,
            "code" | "error" if outcome.is_none() && !value.is_empty() => {
                if !value.bytes().all(|b| b.is_ascii_graphic()) {
                    return None;
                }
                outcome = Some(if key == "code" {
                    Ok(value.into_owned())
                } else if value == "access_denied" {
                    Err(DECLINED.into())
                } else {
                    Err(REGISTRATION.into())
                });
            }
            "state" | "code" | "error" => return None,
            _ => {}
        }
    }
    if matched { outcome } else { None }
}

enum Grant<'a> {
    Login(Authorization),
    Refresh(&'a str),
}

impl Grant<'_> {
    fn form(&self) -> String {
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("client_id", CLIENT_ID)
            .append_pair("scope", SCOPE);
        match self {
            Self::Login(auth) => form
                .append_pair("grant_type", "authorization_code")
                .append_pair("redirect_uri", &auth.redirect)
                .append_pair("code_verifier", &auth.verifier)
                .append_pair("code", &auth.code),
            Self::Refresh(token) => form
                .append_pair("grant_type", "refresh_token")
                .append_pair("refresh_token", token),
        };
        form.finish()
    }
}

const MICROSOFT: &str = "Microsoft";
const XBOX: &str = "Xbox Live";
const XSTS: &str = "Xbox authorization";
const MINECRAFT: &str = "Minecraft sign-in";
const OWNERSHIP: &str = "Java Edition entitlement";
pub(crate) const NO_ENTITLEMENT: &str =
    "Minecraft: Java Edition wasn’t found for this account. Check the account or subscription.";
const PROFILE: &str = "Player profile";

fn agent() -> Agent {
    let timeout = Some(Duration::from_secs(25));
    Agent::new_with_config(
        Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_resolve(timeout)
            .timeout_connect(timeout)
            .timeout_per_read(timeout)
            .timeout_per_write(timeout)
            .timeout_global(Some(Duration::from_secs(60)))
            .build(),
    )
}

fn malformed(stage: &str) -> String {
    format!("{stage} returned incomplete data.")
}

#[derive(Deserialize, Default)]
struct ServiceError {
    error: Option<String>,
    #[serde(rename = "XErr")]
    xbox: Option<u64>,
}

fn failure(stage: &str, status: u16, body: ServiceError) -> String {
    match (stage, status, body.error.as_deref(), body.xbox) {
        (MICROSOFT, _, Some("invalid_grant" | "interaction_required" | "login_required"), _) => {
            "Microsoft authorization expired or was revoked. Sign in again."
        }
        (MICROSOFT, _, Some("invalid_client" | "unauthorized_client" | "invalid_scope"), _) => {
            REGISTRATION
        }
        (MICROSOFT, _, Some("access_denied"), _) => DECLINED,
        (XBOX | XSTS, _, _, Some(2148916233)) => "Create an Xbox profile, then sign in again.",
        (XBOX | XSTS, _, _, Some(2148916235)) => {
            "Xbox services aren’t available for this account’s region."
        }
        (XBOX | XSTS, _, _, Some(2148916236 | 2148916237)) => {
            "Complete age verification with Xbox, then try again."
        }
        (XBOX | XSTS, _, _, Some(2148916238)) => {
            "Ask your family organizer to check Xbox permissions."
        }
        (MINECRAFT, 403, _, _) => {
            "Minecraft refused access (403). Try again later or contact support."
        }
        (PROFILE, 404, _, _) => {
            "No Java Edition profile was found. Finish profile setup in the official launcher."
        }
        _ => return format!("{stage} request failed (HTTP {status})."),
    }
    .into()
}

fn fetch<T: DeserializeOwned>(
    stage: &str,
    response: Result<Response<Body>, ureq::Error>,
) -> Result<T, String> {
    // Never propagate HTTP diagnostics, provider descriptions or response bodies.
    let mut response = response.map_err(|_| format!("Couldn’t connect to {stage}. Try again."))?;
    let status = response.status().as_u16();
    let body = response.body_mut().with_config().limit(1024 * 1024);
    if status != 200 {
        return Err(failure(stage, status, body.read_json().unwrap_or_default()));
    }
    body.read_json().map_err(|_| malformed(stage))
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    #[serde(rename = "expires_in")]
    _expires: NonZeroU64,
}

impl TokenResponse {
    fn microsoft(self, grant: Grant<'_>) -> Result<Tokens, String> {
        let refresh = match (self.refresh_token, grant) {
            (Some(token), _) => token,
            (None, Grant::Refresh(previous)) => previous.to_owned(),
            (None, Grant::Login(_)) => return Err(malformed(MICROSOFT)),
        };
        if self.access_token.is_empty() || refresh.is_empty() {
            return Err(malformed(MICROSOFT));
        }
        Ok(Tokens {
            access: self.access_token,
            refresh,
        })
    }
}

fn exchange(grant: Grant<'_>) -> Result<Tokens, String> {
    let response = agent()
        .post(TOKEN)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(grant.form().as_str());
    fetch::<TokenResponse>(MICROSOFT, response)?.microsoft(grant)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct XboxRequest {
    properties: XboxProperties,
    relying_party: &'static str,
    token_type: &'static str,
}

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "PascalCase")]
enum XboxProperties {
    User {
        auth_method: &'static str,
        site_name: &'static str,
        rps_ticket: String,
    },
    Xsts {
        sandbox_id: &'static str,
        user_tokens: [String; 1],
    },
}

#[derive(Serialize)]
struct MinecraftLogin {
    #[serde(rename = "identityToken")]
    identity_token: String,
}

#[derive(Deserialize)]
struct Xbox {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    claims: Claims,
}

#[derive(Deserialize)]
struct Claims {
    xui: [User; 1],
}

#[derive(Deserialize)]
struct User {
    uhs: String,
}

fn post<T: DeserializeOwned>(
    agent: &Agent,
    stage: &str,
    url: &str,
    body: impl Serialize,
) -> Result<T, String> {
    fetch(
        stage,
        agent
            .post(url)
            .header("Accept", "application/json")
            .send_json(body),
    )
}

fn xbox(
    agent: &Agent,
    stage: &str,
    url: &str,
    relying_party: &'static str,
    properties: XboxProperties,
) -> Result<Xbox, String> {
    let xbox: Xbox = post(
        agent,
        stage,
        url,
        XboxRequest {
            properties,
            relying_party,
            token_type: "JWT",
        },
    )?;
    if xbox.token.is_empty() || xbox.claims.xui[0].uhs.is_empty() {
        return Err(malformed(stage));
    }
    Ok(xbox)
}

#[derive(Deserialize)]
struct Entitlements {
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    name: String,
}

impl Entitlements {
    fn java(&self) -> bool {
        self.items.iter().any(|item| {
            matches!(
                item.name.as_str(),
                "product_minecraft"
                    | "game_minecraft"
                    | "product_game_pass_pc"
                    | "product_game_pass_ultimate"
            )
        })
    }
}

#[derive(Deserialize)]
struct Profile {
    id: String,
    name: String,
}

impl Profile {
    fn identity(self, token: String) -> Result<Identity, String> {
        if self.id.len() != 32
            || !self.id.bytes().all(|b| b.is_ascii_hexdigit())
            || self.name.is_empty()
        {
            return Err(malformed(PROFILE));
        }
        Ok(Identity {
            id: self.id,
            name: self.name,
            token,
        })
    }
}

pub fn verify(access: &str) -> Result<Identity, String> {
    if access.is_empty() {
        return Err(malformed(MICROSOFT));
    }
    let agent = agent();
    let user = xbox(
        &agent,
        XBOX,
        "https://user.auth.xboxlive.com/user/authenticate",
        "http://auth.xboxlive.com",
        XboxProperties::User {
            auth_method: "RPS",
            site_name: "user.auth.xboxlive.com",
            rps_ticket: format!("d={access}"),
        },
    )?;
    let xsts = xbox(
        &agent,
        XSTS,
        "https://xsts.auth.xboxlive.com/xsts/authorize",
        "rp://api.minecraftservices.com/",
        XboxProperties::Xsts {
            sandbox_id: "RETAIL",
            user_tokens: [user.token],
        },
    )?;
    let game: TokenResponse = post(
        &agent,
        MINECRAFT,
        "https://api.minecraftservices.com/authentication/login_with_xbox",
        MinecraftLogin {
            identity_token: format!("XBL3.0 x={};{}", xsts.claims.xui[0].uhs, xsts.token),
        },
    )?;
    if game.access_token.is_empty() {
        return Err(malformed(MINECRAFT));
    }
    let bearer = format!("Bearer {}", game.access_token);
    let get = |url: &str| {
        agent
            .get(url)
            .header("Authorization", bearer.as_str())
            .call()
    };
    let entitlements: Entitlements = fetch(
        OWNERSHIP,
        get("https://api.minecraftservices.com/entitlements/mcstore"),
    )?;
    if !entitlements.java() {
        return Err(NO_ENTITLEMENT.into());
    }
    let profile: Profile = fetch(
        PROFILE,
        get("https://api.minecraftservices.com/minecraft/profile"),
    )?;
    profile.identity(game.access_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login_grant() -> Grant<'static> {
        Grant::Login(Authorization {
            code: "x&y=a+b".into(),
            redirect: "http://localhost:4321".into(),
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into(),
        })
    }

    #[test]
    fn pkce_and_grant_encoding() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let login = login_grant().form();
        assert!(login.contains("code=x%26y%3Da%2Bb"));
        assert!(login.contains("redirect_uri=http%3A%2F%2Flocalhost%3A4321"));
        assert!(login.contains("code_verifier=dBjft"));
        assert!(!login.contains("client_secret"));
        let refresh = Grant::Refresh("a+/b=").form();
        assert!(refresh.contains("refresh_token=a%2B%2Fb%3D"));
        assert!(!refresh.contains("code_verifier"));
    }

    #[test]
    fn only_one_matching_state_host_and_outcome() {
        let parse = |target: &str, headers: &str| {
            callback(
                &format!("GET {target} HTTP/1.1\r\n{headers}"),
                "localhost:4321",
                "match",
            )
        };
        let host = "Host: localhost:4321";
        for target in [
            "/favicon.ico?state=match&code=a",
            "/?code=a",
            "/?state=other&code=a",
            "/?state=match&%73tate=match&code=a",
            "/?state=match&code=",
            "/?state=match&code=a&code=b",
            "/?state=match&code=a&error=access_denied",
            "/?state=match&error=one&error=two",
            "/?state=match&code=a%",
            "/?state=match&code=a#fragment",
        ] {
            assert_eq!(parse(target, host), None);
        }
        let target = "/?state=match&code=a%2B%3D&session_state=extra";
        for headers in [
            "Accept: */*",
            "Host: localhost:4322",
            "Host: example.org:4321",
            "Host: localhost:4321\r\nhost: localhost:4321",
        ] {
            assert_eq!(parse(target, headers), None);
        }
        assert_eq!(parse(target, host), Some(Ok("a+=".into())));
        assert_eq!(
            parse("/?state=match&error=access_denied", host),
            Some(Err(DECLINED.into()))
        );
    }

    #[test]
    fn loopback_ignores_idle_and_unrelated_requests() {
        let timeout = Duration::from_secs(3);
        let mut expected_challenge = String::new();
        let grant = thread::scope(|scope| {
            authorize(&AtomicBool::new(false), timeout, |url| {
                let url = Url::parse(url).unwrap();
                assert_eq!(url.host_str(), Some("login.microsoftonline.com"));
                let fields: std::collections::HashMap<_, _> = url.query_pairs().collect();
                assert_eq!(fields["code_challenge_method"], "S256");
                assert!(!fields.contains_key("code_verifier"));
                expected_challenge = fields["code_challenge"].to_string();
                let redirect = Url::parse(&fields["redirect_uri"]).unwrap();
                let port = redirect.port().unwrap();
                let state = fields["state"].to_string();
                scope.spawn(move || {
                    let address = (Ipv4Addr::LOCALHOST, port);
                    let _idle = TcpStream::connect(address).unwrap();
                    for (state, status) in [("stale", "400 Bad Request"), (state.as_str(), "200 OK")] {
                        let mut socket = TcpStream::connect(address).unwrap();
                        socket.set_read_timeout(Some(timeout)).unwrap();
                        write!(
                            socket,
                            "GET /?state={state}&code=sample%2Bcode HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"
                        )
                        .unwrap();
                        let mut reply = String::new();
                        socket.read_to_string(&mut reply).unwrap();
                        assert!(reply.starts_with(&format!("HTTP/1.1 {status}")));
                        assert!(!reply.contains("sample"));
                    }
                });
                true
            })
            .unwrap()
        });
        assert_eq!(grant.code, "sample+code");
        assert_eq!(challenge(&grant.verifier), expected_challenge);
    }

    #[test]
    fn browser_failure_timeout_and_cancellation() {
        let cancel = AtomicBool::new(false);
        let timeout = Duration::from_secs(1);
        assert!(authorize(&cancel, timeout, |_| false).is_err());
        assert_eq!(
            authorize(&cancel, Duration::ZERO, |_| true).err().unwrap(),
            TIMEOUT
        );
        let result = authorize(&cancel, timeout, |_| {
            cancel.store(true, Ordering::Relaxed);
            true
        });
        assert_eq!(result.err().unwrap(), CANCELLED);
        let result = authorize(&cancel, timeout, |_| panic!("opened after cancellation"));
        assert_eq!(result.err().unwrap(), CANCELLED);
    }

    #[test]
    fn refresh_rotates_or_preserves_only_an_existing_grant() {
        let omitted = || {
            serde_json::from_str::<TokenResponse>(r#"{"access_token":"a","expires_in":3600}"#)
                .unwrap()
        };
        assert!(omitted().microsoft(login_grant()).is_err());
        assert_eq!(
            omitted().microsoft(Grant::Refresh("old")).unwrap().refresh,
            "old"
        );
        let mut rotated = omitted();
        rotated.refresh_token = Some("new".into());
        assert_eq!(
            rotated.microsoft(Grant::Refresh("old")).unwrap().refresh,
            "new"
        );
        assert!(
            serde_json::from_str::<TokenResponse>(r#"{"access_token":"a","expires_in":0}"#)
                .is_err()
        );
    }

    #[test]
    fn stage_errors_do_not_disclose_provider_details() {
        let xbox = serde_json::from_str(r#"{"XErr":2148916238,"Message":"private"}"#).unwrap();
        let message = failure(XSTS, 401, xbox);
        assert!(message.contains("family"));
        assert!(!message.contains("private"));
        let revoked = serde_json::from_str(r#"{"error":"invalid_grant"}"#).unwrap();
        assert!(failure(MICROSOFT, 400, revoked).contains("revoked"));
        assert!(failure(PROFILE, 404, ServiceError::default()).contains("profile setup"));
        assert!(failure(OWNERSHIP, 403, ServiceError::default()).contains("HTTP 403"));
    }

    #[test]
    fn java_entitlements_and_profile_validation() {
        let licensed = |name: &str| {
            serde_json::from_value::<Entitlements>(serde_json::json!({"items": [{"name": name}]}))
                .unwrap()
                .java()
        };
        assert!(!licensed("product_minecraft_bedrock"));
        assert!(licensed("game_minecraft"));
        assert!(licensed("product_game_pass_pc"));
        assert!(licensed("product_game_pass_ultimate"));
        let profile = |id: &str, name: &str| Profile {
            id: id.into(),
            name: name.into(),
        };
        let id = "0123456789abcdef0123456789abcdef";
        assert!(profile(id, "").identity("game".into()).is_err());
        assert!(profile("invalid", "Alex").identity("game".into()).is_err());
        let identity = profile(id, "Alex").identity("game".into()).unwrap();
        assert_eq!(identity.id, id);
        assert_eq!(identity.name, "Alex");
        assert_eq!(identity.token, "game");
    }
}
