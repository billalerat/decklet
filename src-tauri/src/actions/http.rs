use std::time::Duration;

use reqwest::{
    Client, Method, Url,
    header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue},
};
use serde::Deserialize;

use super::ActionResult;

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
#[serde(default)]
pub struct Settings {
    method: String,
    url: String,
    /// One "Name: value" per line.
    headers: String,
    body: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { method: "GET".into(), url: String::new(), headers: String::new(), body: String::new() }
    }
}

pub async fn run(client: &Client, settings: Settings) -> ActionResult {
    let method: Method = match settings.method.as_str() {
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" => settings.method.parse().map_err(|_| "Méthode invalide.")?,
        other => return Err(format!("Méthode non prise en charge : {other}")),
    };
    let text = settings.url.trim();
    if text.is_empty() {
        return Err("Indique une adresse.".into());
    }
    let url = Url::parse(text).ok().filter(|url| matches!(url.scheme(), "http" | "https"));
    let url = url.ok_or("L’adresse doit commencer par http:// ou https://.")?;

    let mut headers = parse_headers(&settings.headers)?;
    let has_body = method != Method::GET && !settings.body.is_empty();
    if has_body && !headers.contains_key(CONTENT_TYPE) {
        let json = serde_json::from_str::<serde_json::Value>(&settings.body).is_ok();
        let mime = if json { "application/json" } else { "text/plain; charset=utf-8" };
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    }
    let mut request = client.request(method, url).headers(headers).timeout(TIMEOUT);
    if has_body {
        request = request.body(settings.body);
    }
    let response = request.send().await.map_err(describe)?;
    let status = response.status();
    if status.is_success() { Ok(format!("Réponse {status}.")) } else { Err(format!("Réponse {status}.")) }
}

fn parse_headers(text: &str) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let invalid = || format!("En-tête invalide : « {line} ». Format attendu : Nom: valeur");
        let (name, value) = line.split_once(':').ok_or_else(invalid)?;
        let name: HeaderName = name.trim().parse().map_err(|_| invalid())?;
        headers.append(name, value.trim().parse().map_err(|_| invalid())?);
    }
    Ok(headers)
}

fn describe(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "Pas de réponse après 10 secondes.".into()
    } else if error.is_connect() {
        "Connexion impossible à ce serveur.".into()
    } else {
        format!("Requête impossible : {error}")
    }
}

#[cfg(test)]
mod tests {
    use axum::{Router, http::{HeaderMap, StatusCode}, routing::{get, post}};

    use super::*;

    async fn server() -> String {
        let router = Router::new()
            .route("/ok", get(|| async { "fine" }))
            .route("/broken", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
            .route(
                "/echo",
                post(|headers: HeaderMap, body: String| async move {
                    let json = headers.get("content-type").is_some_and(|value| value == "application/json");
                    let secret = headers.get("x-key").is_some_and(|value| value == "a:b");
                    if json && secret && body == r#"{"on":true}"# { StatusCode::CREATED } else { StatusCode::BAD_REQUEST }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        format!("http://{address}")
    }

    fn settings(method: &str, url: String) -> Settings {
        Settings { method: method.into(), url, ..Settings::default() }
    }

    #[tokio::test]
    async fn reports_the_status() {
        let (client, base) = (Client::new(), server().await);
        assert!(run(&client, settings("GET", format!("{base}/ok"))).await.unwrap().contains("200"));
        assert!(run(&client, settings("GET", format!("{base}/broken"))).await.unwrap_err().contains("500"));
    }

    #[tokio::test]
    async fn sends_headers_and_json_body() {
        let mut settings = settings("POST", format!("{}/echo", server().await));
        settings.headers = "X-Key: a:b\n\n".into();
        settings.body = r#"{"on":true}"#.into();
        assert!(run(&Client::new(), settings).await.unwrap().contains("201"));
    }

    #[tokio::test]
    async fn explains_bad_settings() {
        let client = Client::new();
        assert!(run(&client, settings("GET", String::new())).await.is_err());
        assert!(run(&client, settings("GET", "ftp://x".into())).await.unwrap_err().contains("http"));
        assert!(run(&client, settings("GET", "http://127.0.0.1:1".into())).await.unwrap_err().contains("Connexion"));
        assert!(parse_headers("no colon").is_err());
    }
}
