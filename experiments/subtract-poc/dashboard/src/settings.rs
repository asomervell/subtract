use std::{collections::BTreeSet, env, path::PathBuf};

use laravel::http::client::{Client, reqwest::redirect::Policy};
use url::Url;

pub(crate) const MAC_PREVIEW_ZIP: &str = "Subtract-Pilot-Preview-Apple-Silicon.zip";
pub(crate) const MAC_RELEASE_ZIP: &str = "Subtract-Team-Pilot.zip";

pub(crate) struct Settings {
    pub(crate) origin: Url,
    pub(crate) beta_emails: BTreeSet<String>,
    pub(crate) mac_download: Option<PathBuf>,
    pub(crate) stripe: Option<Stripe>,
}

pub(crate) struct Stripe {
    pub(crate) client: Client,
    pub(crate) secret_key: String,
    pub(crate) webhook_secret: String,
    pub(crate) price_id: String,
}

impl Settings {
    pub(crate) fn from_env() -> Result<Self, &'static str> {
        let origin = web_url(&required("APP_URL")?).ok_or("APP_URL must use HTTPS")?;
        let local = env::var("APP_ENV").as_deref() == Ok("local")
            && matches!(origin.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if (origin.scheme() != "https" && !local)
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
        {
            return Err("APP_URL must be an HTTPS origin (or a local loopback origin)");
        }
        let key = required("APP_KEY")?;
        if key
            .strip_prefix("base64:")
            .and_then(|key| {
                use base64::{Engine as _, engine::general_purpose::STANDARD};
                STANDARD.decode(key).ok()
            })
            .is_none_or(|key| key.len() != 32)
        {
            return Err("APP_KEY must be a base64: key with 32 random bytes");
        }
        required("DATABASE_URL")?;
        required("GOOGLE_CLIENT_ID")?;
        required("GOOGLE_CLIENT_SECRET")?;

        let beta_emails: BTreeSet<_> = required("SUBTRACT_BETA_EMAILS")?
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        if beta_emails.is_empty() || beta_emails.iter().any(|email| !email.contains('@')) {
            return Err("SUBTRACT_BETA_EMAILS must contain comma-separated email addresses");
        }

        let mac_download = optional("MAC_DOWNLOAD_FILE").map(PathBuf::from);
        if mac_download
            .as_ref()
            .is_some_and(|path| !path.is_absolute() || !path.is_file())
        {
            return Err("MAC_DOWNLOAD_FILE must be an absolute path to the Mac ZIP");
        }

        Ok(Self {
            origin,
            beta_emails,
            mac_download,
            stripe: Stripe::from_env()?,
        })
    }

    pub(crate) fn allows_email(&self, email: &str) -> bool {
        self.beta_emails.contains(&email.to_ascii_lowercase())
    }

    pub(crate) fn has_mac_preview(&self) -> bool {
        self.mac_download
            .as_deref()
            .and_then(std::path::Path::file_name)
            .is_some_and(|name| name == MAC_PREVIEW_ZIP)
    }
}

impl Stripe {
    fn from_env() -> Result<Option<Self>, &'static str> {
        let (secret_key, webhook_secret, price_id) = match (
            optional("STRIPE_TEST_SECRET_KEY"),
            optional("STRIPE_TEST_WEBHOOK_SECRET"),
            optional("STRIPE_TEST_PRICE_ID"),
        ) {
            (None, None, None) => return Ok(None),
            (Some(secret_key), Some(webhook_secret), Some(price_id))
                if secret_key.starts_with("sk_test_")
                    && webhook_secret.starts_with("whsec_")
                    && price_id.starts_with("price_") =>
            {
                (secret_key, webhook_secret, price_id)
            }
            _ => {
                return Err(
                    "Stripe requires a test secret key, webhook secret and test Price ID together",
                );
            }
        };

        let client = Client::new()
            .configure_transport(|transport| transport.https_only(true).redirect(Policy::none()));
        Ok(Some(Self {
            client,
            secret_key,
            webhook_secret,
            price_id,
        }))
    }
}

fn web_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn required(key: &'static str) -> Result<String, &'static str> {
    optional(key).ok_or(key)
}

fn optional(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.trim().is_empty())
}
