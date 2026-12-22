//! Permission to control Discord, as a public client: no application password to keep.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::ipc::{Client, RpcError};

const SCOPES: [&str; 4] = ["identify", "rpc", "rpc.voice.read", "rpc.voice.write"];
/// Known by the Discord app but absent from its official documentation: they may stop working.
pub const SCREEN_SCOPE: &str = "rpc.screenshare.write";
pub const VIDEO_SCOPE: &str = "rpc.video.write";
const EXTRA_SCOPES: [&str; 4] = ["rpc.screenshare.read", SCREEN_SCOPE, "rpc.video.read", VIDEO_SCOPE];
/// Never opened, but Discord wants the same address as on its developer portal.
pub const REDIRECT_URI: &str = "http://localhost";
pub const MISSING_REDIRECT: &str = "Il manque la redirection. Sur le portail Discord, page OAuth2 de ton application : \
    « Ajouter Redirect », écris http://localhost, puis enregistre les modifications.";
/// The time to notice the question in Discord and answer it.
const CONSENT_TIMEOUT: Duration = Duration::from_secs(180);
const RENEW_BEFORE: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tokens {
    pub access: String,
    refresh: String,
    /// Seconds since 1970.
    expires: u64,
}

impl Tokens {
    pub fn is_old(&self) -> bool {
        now() + RENEW_BEFORE > self.expires
    }
}

pub struct TokenServer<'a> {
    pub http: &'a reqwest::Client,
    pub base: &'a str,
    pub client_id: &'a str,
}

/// Asks the user inside Discord, then gets the tokens.
pub async fn authorize(client: &Client, server: &TokenServer<'_>) -> Result<Tokens> {
    match ask(client, server, &[SCOPES, EXTRA_SCOPES].concat()).await {
        Err(error) if error.downcast_ref::<RpcError>().is_some_and(|error| error.message.contains("scope")) => {
            log::warn!("discord refused the extra permissions: {error}");
            ask(client, server, &SCOPES).await
        }
        result => result,
    }
}

async fn ask(client: &Client, server: &TokenServer<'_>, scopes: &[&str]) -> Result<Tokens> {
    // Proves that the exchange below comes from the program that asked (PKCE).
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let arguments = json!({
        "client_id": server.client_id,
        "scopes": scopes,
        "code_challenge": challenge,
        "code_challenge_method": "S256",
    });
    let answer = client.request_slowly("AUTHORIZE", arguments, CONSENT_TIMEOUT).await?;
    let code = answer["code"].as_str().context("Discord n’a pas donné son accord.")?;
    server
        .request(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", &verifier),
        ])
        .await
}

impl TokenServer<'_> {
    pub async fn renew(&self, tokens: &Tokens) -> Result<Tokens> {
        self.request(&[("grant_type", "refresh_token"), ("refresh_token", &tokens.refresh)]).await
    }

    /// Best effort: the tokens are forgotten here in any case.
    pub async fn revoke(&self, tokens: &Tokens) {
        let form = [("client_id", self.client_id), ("token", tokens.access.as_str())];
        let request = self.http.post(format!("{}/oauth2/token/revoke", self.base)).form(&form);
        if let Err(error) = request.timeout(Duration::from_secs(10)).send().await {
            log::warn!("discord access not revoked: {}", error.without_url());
        }
    }

    async fn request(&self, form: &[(&str, &str)]) -> Result<Tokens> {
        #[derive(Deserialize)]
        struct Answer {
            access_token: String,
            refresh_token: String,
            expires_in: u64,
        }
        let form: Vec<_> = form.iter().copied().chain([("client_id", self.client_id)]).collect();
        let request = self.http.post(format!("{}/oauth2/token", self.base)).form(&form);
        let response = request.timeout(Duration::from_secs(15)).send().await.context("discord.com est injoignable")?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or_default();
        if !status.is_success() {
            bail!(explain(&body, status.as_u16()));
        }
        let answer: Answer = serde_json::from_value(body).context("Réponse inattendue de discord.com")?;
        Ok(Tokens {
            access: answer.access_token,
            refresh: answer.refresh_token,
            expires: now() + answer.expires_in,
        })
    }
}

fn explain(body: &Value, status: u16) -> String {
    let detail = body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("sans détail");
    if body["error"] == "invalid_client" {
        return "Sur le portail Discord, page OAuth2 de ton application : active « Client public » (Public Client), \
            puis enregistre les modifications."
            .into();
    }
    if detail.contains("redirect_uri") {
        return MISSING_REDIRECT.into();
    }
    format!("discord.com a refusé : {detail} ({status}).")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
