use super::*;
use serde_json::{Value, json};
use ureq::{
    Body, SendBody,
    http::{Request, Response},
    middleware::MiddlewareNext,
};

fn response(status: u16, body: &str) -> Response<Body> {
    Response::builder()
        .status(status)
        .body(Body::builder().data(body))
        .unwrap()
}

// Intercept before transport so even an unexpected endpoint cannot reach a real account.
fn intercepted(deny: &'static str) -> Agent {
    let config = agent_config().middleware(move |req: Request<SendBody>, _: MiddlewareNext| {
        let (req, body) = req.into_parts();
        let url = req.uri.to_string();
        let headers = &req.headers;
        assert_eq!(headers["Accept"], "application/json");
        let get = matches!(req.uri.path(), "/entitlements/mcstore" | "/minecraft/profile");
        if get {
            assert_eq!(req.method, "GET");
            assert_eq!(headers["Authorization"], "Bearer private-game");
        } else {
            assert_eq!(req.method, "POST");
            assert!(!headers.contains_key("Authorization"));
        }
        if req.uri.host().unwrap().ends_with(".xboxlive.com") {
            assert_eq!(headers["x-xbl-contract-version"], "1");
        } else {
            assert!(!headers.contains_key("x-xbl-contract-version"));
        }
        let json_body = || serde_json::from_reader::<_, Value>(body.into_reader()).unwrap();
        let data = match url.as_str() {
            TOKEN => {
                assert_eq!(headers["Content-Type"], "application/x-www-form-urlencoded");
                r#"{"access_token":"private-access","refresh_token":"private-refresh","expires_in":3600}"#
            }
            "https://user.auth.xboxlive.com/user/authenticate" => {
                assert_eq!(json_body(), json!({
                    "Properties": {"AuthMethod":"RPS", "SiteName":"user.auth.xboxlive.com", "RpsTicket":"d=private-access"},
                    "RelyingParty":"http://auth.xboxlive.com", "TokenType":"JWT"
                }));
                r#"{"Token":"private-user","DisplayClaims":{"xui":[{"uhs":"private-uhs"}]}}"#
            }
            "https://xsts.auth.xboxlive.com/xsts/authorize" => {
                assert_eq!(json_body(), json!({
                    "Properties": {"SandboxId":"RETAIL", "UserTokens":["private-user"]},
                    "RelyingParty":"rp://api.minecraftservices.com/", "TokenType":"JWT"
                }));
                r#"{"Token":"private-xsts","DisplayClaims":{"xui":[{"uhs":"private-hash"}]}}"#
            }
            "https://api.minecraftservices.com/authentication/login_with_xbox" => {
                assert_eq!(json_body(), json!({"identityToken":"XBL3.0 x=private-hash;private-xsts"}));
                r#"{"access_token":"private-game","expires_in":3600}"#
            }
            "https://api.minecraftservices.com/entitlements/mcstore" => {
                if deny == "unlicensed" {
                    r#"{"items":[]}"#
                } else {
                    r#"{"items":[{"name":"product_minecraft"}]}"#
                }
            }
            "https://api.minecraftservices.com/minecraft/profile" => {
                r#"{"id":"0123456789abcdef0123456789abcdef","name":"Alex"}"#
            }
            _ => panic!("unexpected sign-in endpoint"),
        };
        Ok(if req.uri.path() == deny {
            response(403, "<html>private-user@example.org?code=private-code</html>")
        } else {
            response(200, data)
        })
    });
    Agent::new_with_config(config.build())
}

#[test]
fn html_403_identifies_each_request_without_disclosing_secrets() {
    let token = "/consumers/oauth2/v2.0/token";
    for (path, label, advice) in [
        (token, "OAuth code exchange", "localhost"),
        (token, "OAuth refresh", "renew Microsoft"),
        ("/user/authenticate", "Xbox Live", "xbox.com"),
        ("/xsts/authorize", "XSTS", "privacy"),
        (
            "/authentication/login_with_xbox",
            "Minecraft sign-in",
            "API access",
        ),
        ("/entitlements/mcstore", "entitlements", "Game Pass"),
        ("/minecraft/profile", "player profile", "official launcher"),
    ] {
        let agent = intercepted(path);
        let grant = if label == "OAuth code exchange" {
            Grant::Login(Authorization {
                code: "private-code".into(),
                redirect: "http://localhost:1234".into(),
                verifier: "private-verifier".into(),
            })
        } else {
            Grant::Refresh("private-refresh")
        };
        let error = exchange(&agent, grant)
            .and_then(|tokens| verify_with(&agent, &tokens.access))
            .err()
            .unwrap();
        assert!(
            error.contains(label) && error.contains("HTTP 403"),
            "{error}"
        );
        assert!(error.contains(advice), "{error}");
        assert_ne!(error, NO_ENTITLEMENT);
        for secret in ["private", "<html>", "https://", "Bearer", CLIENT_ID] {
            assert!(!error.contains(secret));
        }
    }
}

#[test]
fn only_confirmed_entitlement_loss_returns_the_accounts_sentinel() {
    let error = verify_with(&intercepted("unlicensed"), "private-access")
        .err()
        .unwrap();
    assert_eq!(error, NO_ENTITLEMENT);
    let identity = verify_with(&intercepted(""), "private-access").unwrap();
    assert_eq!(identity.name, "Alex");
    assert_eq!(identity.token, "private-game");
}

fn error(stage: Stage, status: u16, data: &str) -> String {
    fetch::<TokenResponse>(stage, Ok(response(status, data)))
        .err()
        .unwrap()
}

#[test]
fn xbox_codes_only_select_local_advice() {
    for (code, advice) in [
        ("2148916233", "Create an Xbox profile"),
        ("2148916235", "region"),
        ("2148916236", "age verification"),
        ("2148916237", "age verification"),
        (r#""2148916238""#, "family organizer"),
    ] {
        let data = format!(r#"{{"XErr":{code},"Message":"private","Redirect":"https://private"}}"#);
        for stage in [Stage::Xbox, Stage::Xsts] {
            let message = error(stage, 401, &data);
            assert!(message.contains(advice) && message.contains("HTTP 401"));
            assert!(!message.contains("private"));
        }
    }
    let unknown = error(Stage::Xsts, 403, r#"{"XErr":"private"}"#);
    assert!(unknown.contains("HTTP 403") && !unknown.contains("private"));
}

#[test]
fn provider_and_transport_diagnostics_are_not_displayed() {
    let revoked = error(
        Stage::Refresh,
        400,
        r#"{"error":"invalid_grant","error_description":"private"}"#,
    );
    assert!(revoked.contains("revoked") && revoked.contains("HTTP 400"));
    assert!(!revoked.contains("private"));
    let profile = error(Stage::Profile, 404, "private");
    assert!(profile.contains("profile setup") && profile.contains("HTTP 404"));
    let malformed = error(Stage::Code, 200, r#"{"access_token":"private"}"#);
    assert!(malformed.contains("HTTP 200") && !malformed.contains("private"));
    let transport = std::io::Error::other("https://private/?code=private");
    let message = fetch::<Xbox>(Stage::Xbox, Err(transport.into()))
        .err()
        .unwrap();
    assert!(message.contains("Xbox Live") && !message.contains("private"));
    assert!(!message.contains("HTTP"));
}
