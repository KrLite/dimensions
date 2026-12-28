use serde::{Deserialize, de::DeserializeOwned};
use ureq::{Body, http::Response};

use super::{DECLINED, REGISTRATION};

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Code,
    Refresh,
    Xbox,
    Xsts,
    Minecraft,
    Entitlements,
    Profile,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::Code => "Microsoft OAuth code exchange",
            Self::Refresh => "Microsoft OAuth refresh",
            Self::Xbox => "Xbox Live sign-in",
            Self::Xsts => "Xbox XSTS authorization",
            Self::Minecraft => "Minecraft sign-in",
            Self::Entitlements => "Minecraft Java Edition entitlements",
            Self::Profile => "Minecraft player profile",
        }
    }

    pub(super) fn malformed(self) -> String {
        format!("{} (HTTP 200): Invalid response. Try again.", self.name())
    }

    fn failure(self, status: u16, hint: Option<&'static str>) -> String {
        let advice = hint.unwrap_or(match (self, status) {
            (_, 429) => "Too many requests. Wait before trying again.",
            (_, 500..=599) => "The service is unavailable. Try again later.",
            (Self::Profile, 404) => {
                "No Java Edition profile was found. Finish profile setup in the official launcher."
            }
            (Self::Code, _) => {
                "Start sign-in again. If it persists, check the app’s localhost redirect and Xbox Live consent."
            }
            (Self::Refresh, _) => "Sign in again to renew Microsoft authorization.",
            (Self::Xbox, _) => "Sign in at xbox.com to check your Xbox profile and accept any pending terms.",
            (Self::Xsts, _) => "Check Xbox privacy and family settings for this account.",
            (Self::Minecraft, 403) => {
                "Try the official launcher. If it works, ask the Dimensions developer to check this app’s Minecraft Services API access."
            }
            (Self::Minecraft, _) => "Sign in again to renew your Xbox authorization for Minecraft.",
            (Self::Entitlements, _) => {
                "Couldn’t verify ownership. Check Java Edition or Game Pass on this account in the official launcher."
            }
            (Self::Profile, _) => "Check your Java Edition profile in the official launcher and try again.",
        });
        format!("{} (HTTP {status}): {advice}", self.name())
    }
}

#[derive(Deserialize)]
struct OAuthError {
    error: String,
}

impl OAuthError {
    fn hint(self) -> Option<&'static str> {
        match self.error.as_str() {
            "invalid_grant" | "interaction_required" | "login_required" => {
                Some("Microsoft authorization expired or was revoked. Sign in again.")
            }
            "invalid_client" | "unauthorized_client" | "invalid_scope" => Some(REGISTRATION),
            "access_denied" => Some(DECLINED),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct XboxError {
    #[serde(rename = "XErr")]
    code: XboxCode,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum XboxCode {
    Number(u64),
    Text(String),
}

impl XboxError {
    fn hint(self) -> Option<&'static str> {
        let code = match self.code {
            XboxCode::Number(code) => code,
            XboxCode::Text(text) => text.parse().ok()?,
        };
        match code {
            2148916233 => Some("Create an Xbox profile, then sign in again."),
            2148916235 => Some("Xbox services aren’t available for this account’s region."),
            2148916236 | 2148916237 => Some("Complete age verification with Xbox, then try again."),
            2148916238 => Some("Ask your family organizer to check Xbox permissions."),
            _ => None,
        }
    }
}

pub(super) fn fetch<T: DeserializeOwned>(
    stage: Stage,
    response: Result<Response<Body>, ureq::Error>,
) -> Result<T, String> {
    // Only the status and local, allowlisted hints can leave this boundary. Even
    // transport errors and HTML error pages may contain credentials or URLs.
    let mut response = response.map_err(|error| match error {
        ureq::Error::StatusCode(status) => stage.failure(status, None),
        _ => format!(
            "{}: Check your network connection and try again.",
            stage.name()
        ),
    })?;
    let status = response.status().as_u16();
    let body = response.body_mut().with_config().limit(1024 * 1024);
    if status == 200 {
        return body.read_json().map_err(|_| stage.malformed());
    }
    let hint = match stage {
        Stage::Code | Stage::Refresh => body.read_json().ok().and_then(OAuthError::hint),
        Stage::Xbox | Stage::Xsts => body.read_json().ok().and_then(XboxError::hint),
        _ => None,
    };
    Err(stage.failure(status, hint))
}
