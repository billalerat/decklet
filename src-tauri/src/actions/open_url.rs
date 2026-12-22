use serde::Deserialize;
use url::Url;

use super::ActionResult;

#[derive(Deserialize)]
pub struct Settings {
    #[serde(default)]
    url: String,
}

pub async fn run(settings: Settings) -> ActionResult {
    open(&settings.url).await
}

pub async fn open(address: &str) -> ActionResult {
    let url = normalize(address)?;
    super::launch::open(url.as_str().into(), String::new()).await?;
    Ok("Adresse ouverte.".into())
}

/// Accepts "example.com" and "localhost:3000", and app links such as "spotify:" or "steam://".
pub fn normalize(text: &str) -> Result<Url, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Indique une adresse.".into());
    }
    let url = if has_scheme(text) {
        Url::parse(text)
    } else {
        // Local servers rarely have a certificate.
        let is_local = text.starts_with("localhost") || text.starts_with(|c: char| c.is_ascii_digit());
        Url::parse(&format!("{}://{text}", if is_local { "http" } else { "https" }))
    }
    .map_err(|_| "Adresse invalide.".to_owned())?;
    match url.scheme() {
        // Opening a file would run it: that is the job of the "launch" action.
        "file" | "javascript" | "data" | "vbscript" => Err("Ce type d’adresse n’est pas accepté.".into()),
        _ => Ok(url),
    }
}

/// "spotify:x" has one, "localhost:3000" and "example.com/a:b" do not.
fn has_scheme(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, rest)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            && !rest.starts_with(|c: char| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn completes_and_filters_addresses() {
        let ok = |text| normalize(text).unwrap().to_string();
        assert_eq!(ok(" example.com "), "https://example.com/");
        assert_eq!(ok("localhost:3000/x"), "http://localhost:3000/x");
        assert_eq!(ok("192.168.1.10/api"), "http://192.168.1.10/api");
        assert_eq!(ok("example.com/a:b"), "https://example.com/a:b");
        assert_eq!(ok("http://localhost:3000"), "http://localhost:3000/");
        assert_eq!(ok("spotify:track:42"), "spotify:track:42");
        for bad in ["", "file:///C:/Windows/notepad.exe", "javascript:alert(1)", "http://"] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
    }
}
