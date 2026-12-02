use laravel::auth::social::{self, Provider};
use laravel::axum::http::header;
use laravel::db;
use laravel::http::File;
use laravel::prelude::*;
use laravel::{Result, abort, abort_with};
use uuid::Uuid;

use crate::{
    computers,
    settings::{MAC_PREVIEW_ZIP, MAC_RELEASE_ZIP, Settings},
    ui,
};

const ACCOUNT_ID: &str = "subtract_account";

#[derive(Debug)]
pub(crate) struct Account {
    pub(crate) id: Uuid,
    pub(crate) email: String,
    pub(crate) customer_id: Option<String>,
    pub(crate) subscription: Option<String>,
}

pub(crate) async fn account(session: &Session, settings: &Settings) -> Result<Option<Account>> {
    let Some(id) = session.get::<Uuid>(ACCOUNT_ID) else {
        return Ok(None);
    };
    let row = db::query!("SELECT id, email, stripe_customer_id, stripe_subscription_status FROM accounts WHERE id = {id}")
        .select_one()
        .await?;
    let Some(row) = row else { return Ok(None) };
    let email: String = row.try_get("email")?;
    if !settings.allows_email(&email) {
        session.invalidate()?;
        return Ok(None);
    }
    Ok(Some(Account {
        id: row.try_get("id")?,
        email,
        customer_id: row.try_get("stripe_customer_id")?,
        subscription: row.try_get("stripe_subscription_status")?,
    }))
}

pub(crate) async fn require(session: &Session, settings: &Settings) -> Result<Account> {
    account(session, settings)
        .await?
        .ok_or_else(|| abort_with(401, "Sign in to continue."))
}

pub(crate) async fn home(session: Session, settings: Inject<Settings>) -> Result<Response> {
    let Some(account) = account(&session, &settings).await? else {
        return Ok(ui::sign_in());
    };
    let computers = computers::list(account.id).await?;
    let accepting = computers::accepting().await?;
    Ok(ui::home(
        &session, &settings, &account, &computers, accepting,
    ))
}

pub(crate) async fn login() -> Result<Redirect> {
    social::redirect(Provider::GOOGLE)
}

pub(crate) async fn callback(session: Session, settings: Inject<Settings>) -> Result<Redirect> {
    let profile = social::user(Provider::GOOGLE).await?;
    let email = profile
        .verified_email()
        .filter(|email| settings.allows_email(email))
        .ok_or_else(|| abort_with(403, "This Google account is outside the Subtract beta."))?;
    let subject = &profile.id;
    let row = db::query!(
        "INSERT INTO accounts (google_subject, email) VALUES ({subject}, {email})
         ON CONFLICT (google_subject) DO UPDATE SET email = EXCLUDED.email
         RETURNING id"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::Error::msg("Google account upsert returned no ID"))?;
    let id: Uuid = row.try_get("id")?;
    session.regenerate()?;
    session.put(ACCOUNT_ID, id);
    Ok(ui::redirect("/"))
}

pub(crate) async fn sign_out(session: Session) -> Result<Redirect> {
    session.invalidate()?;
    Ok(ui::redirect("/"))
}

pub(crate) async fn download(session: Session, settings: Inject<Settings>) -> Result<File> {
    require(&session, &settings).await?;
    let path = settings.mac_download.as_ref().ok_or_else(|| abort(404))?;
    let filename = if settings.has_mac_preview() {
        MAC_PREVIEW_ZIP
    } else {
        MAC_RELEASE_ZIP
    };
    Ok(File::download(path)
        .name(filename)
        .content_type("application/zip")
        .with_header(header::CACHE_CONTROL, "no-store")
        .with_header(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
}
