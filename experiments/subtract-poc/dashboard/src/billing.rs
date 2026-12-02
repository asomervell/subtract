use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use laravel::axum::body::Bytes;
use laravel::axum::http::HeaderMap;
use laravel::db;
use laravel::http::client::PendingRequest;
use laravel::prelude::*;
use laravel::{Result, abort, abort_with};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;
use url::Url;
use uuid::Uuid;

use crate::{
    accounts, computers,
    settings::{Settings, Stripe},
    ui,
};

const ROOT: &str = "https://api.stripe.com/v1";
const ACCOUNT_METADATA: &str = "subtract_poc_account";
pub(crate) const CHECKOUT_NONCE: &str = "stripe_checkout_nonce";

#[derive(Deserialize)]
struct Checkout {
    url: Url,
    livemode: bool,
}

pub(crate) async fn checkout(session: Session, settings: Inject<Settings>) -> Result<Redirect> {
    let account = accounts::require(&session, &settings).await?;
    computers::require_accepting().await?;
    let stripe = settings.stripe.as_ref().ok_or_else(|| abort(404))?;
    if account
        .subscription
        .as_deref()
        .is_some_and(|status| !matches!(status, "canceled" | "incomplete_expired"))
    {
        return Err(abort_with(409, "A test subscription already exists."));
    }
    let nonce = session
        .get::<Uuid>(CHECKOUT_NONCE)
        .ok_or_else(|| abort_with(409, "Open the dashboard before starting checkout."))?;
    let origin = settings.origin.as_str().trim_end_matches('/');
    let completed = format!("{origin}/?checkout=complete");
    let canceled = format!("{origin}/?checkout=canceled");
    let account_id = account.id.to_string();
    let metadata = format!("subscription_data[metadata][{ACCOUNT_METADATA}]");
    let mut form = vec![
        ("mode", "subscription"),
        ("line_items[0][price]", stripe.price_id.as_str()),
        ("line_items[0][quantity]", "1"),
        ("client_reference_id", account_id.as_str()),
        ("success_url", completed.as_str()),
        ("cancel_url", canceled.as_str()),
        (metadata.as_str(), account_id.as_str()),
    ];
    if let Some(customer) = &account.customer_id {
        form.push(("customer", customer));
    } else {
        form.push(("customer_email", &account.email));
    }
    let checkout: Checkout = request(
        stripe
            .client
            .post(format!("{ROOT}/checkout/sessions"))
            .token(&stripe.secret_key)
            .header(
                "Idempotency-Key",
                format!("subtract-poc-{account_id}-{nonce}"),
            )
            .form(form),
    )
    .await?;
    if checkout.livemode
        || checkout.url.scheme() != "https"
        || checkout.url.host_str() != Some("checkout.stripe.com")
        || !checkout.url.username().is_empty()
        || checkout.url.password().is_some()
    {
        return Err(stripe_unavailable());
    }
    Ok(ui::redirect(checkout.url.as_str()))
}

#[derive(Deserialize)]
struct Event {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    livemode: bool,
    data: EventData,
}

#[derive(Deserialize)]
struct EventData {
    object: Value,
}

pub(crate) async fn webhook(
    settings: Inject<Settings>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode> {
    let stripe = settings.stripe.as_ref().ok_or_else(|| abort(404))?;
    let signature = headers
        .get("stripe-signature")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| abort(400))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| laravel::Error::msg("system clock precedes Unix epoch"))?
        .as_secs();
    if !verify_signature(&stripe.webhook_secret, signature, &body, now) {
        return Err(abort(400));
    }
    let event: Event = serde_json::from_slice(&body).map_err(|_| abort(400))?;
    if event.livemode || !stripe_id(&event.id, "evt_") {
        return Err(abort(400));
    }
    let Some((account, customer)) = event.affected_account() else {
        return Ok(StatusCode::NO_CONTENT);
    };
    reconcile(stripe, &event.id, account, customer).await?;
    Ok(StatusCode::NO_CONTENT)
}

impl Event {
    fn affected_account(&self) -> Option<(Uuid, &str)> {
        let object = &self.data.object;
        let account = match self.kind.as_str() {
            "checkout.session.completed" if object["mode"].as_str() == Some("subscription") => {
                object["client_reference_id"].as_str()?
            }
            "customer.subscription.created"
            | "customer.subscription.updated"
            | "customer.subscription.deleted" => object["metadata"][ACCOUNT_METADATA].as_str()?,
            _ => return None,
        };
        let customer = object["customer"].as_str()?;
        Some((Uuid::parse_str(account).ok()?, customer))
            .filter(|(_, customer)| stripe_id(customer, "cus_"))
    }
}

async fn reconcile(stripe: &Stripe, event: &str, account: Uuid, customer: &str) -> Result<()> {
    db::transaction(async |tx| {
        let row = db::query!(tx, "SELECT stripe_customer_id FROM accounts WHERE id = {account} FOR UPDATE")
            .select_one().await?;
        let Some(row) = row else { return Ok(()) };
        let known: Option<String> = row.try_get("stripe_customer_id")?;
        if known.as_deref().is_some_and(|id| id != customer) {
            return Ok(());
        }
        let accepted = db::query!(tx,
            "INSERT INTO stripe_events (id) VALUES ({event}) ON CONFLICT (id) DO NOTHING RETURNING id"
        ).insert_returning().await?;
        if accepted.is_none() {
            return Ok(());
        }

        let subscriptions: SubscriptionList = request(
            stripe.client.get(format!("{ROOT}/subscriptions"))
                .token(&stripe.secret_key)
                .query([("customer", customer), ("status", "all"), ("limit", "100")]),
        ).await?;
        let account_id = account.to_string();
        let status = subscriptions.data.iter()
            .filter(|sub| !sub.livemode && sub.customer == customer
                && sub.metadata.get(ACCOUNT_METADATA).and_then(Value::as_str) == Some(account_id.as_str()))
            .max_by_key(|sub| (sub.status_rank(), sub.created))
            .map(|sub| sub.status.as_str());
        if let Some(status) = status {
            db::query!(tx,
                "UPDATE accounts SET stripe_customer_id = {customer}, stripe_subscription_status = {status}
                 WHERE id = {account}"
            ).update().await?;
        }
        Ok(())
    }).await
}

#[derive(Deserialize)]
struct SubscriptionList {
    data: Vec<Subscription>,
}

#[derive(Deserialize)]
struct Subscription {
    status: String,
    created: i64,
    livemode: bool,
    customer: String,
    metadata: Value,
}

impl Subscription {
    fn status_rank(&self) -> u8 {
        match self.status.as_str() {
            "active" | "trialing" => 2,
            "canceled" | "incomplete_expired" => 0,
            _ => 1,
        }
    }
}

async fn request<T: serde::de::DeserializeOwned>(request: PendingRequest) -> Result<T> {
    let response = request
        .timeout(8.seconds())
        .await
        .map_err(|_| stripe_unavailable())?;
    if !response.successful() {
        return Err(stripe_unavailable());
    }
    response.json().map_err(|_| stripe_unavailable())
}

fn stripe_unavailable() -> laravel::Error {
    abort_with(502, "Stripe test billing is temporarily unavailable.")
}

fn stripe_id(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix).is_some_and(|rest| {
        (1..=128).contains(&rest.len())
            && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

fn verify_signature(secret: &str, signature: &str, body: &[u8], now: u64) -> bool {
    let fields = || {
        signature
            .split(',')
            .filter_map(|part| part.trim().split_once('='))
    };
    let mut timestamps = fields().filter_map(|(key, value)| (key == "t").then_some(value));
    let Some(timestamp) = timestamps.next() else {
        return false;
    };
    if timestamps.next().is_some()
        || timestamp
            .parse::<u64>()
            .ok()
            .is_none_or(|timestamp| timestamp.abs_diff(now) > 300)
    {
        return false;
    }
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    fields().filter(|(key, _)| *key == "v1").any(|(_, value)| {
        let mut given = [0_u8; 32];
        hex::decode_to_slice(value, &mut given).is_ok() && mac.clone().verify_slice(&given).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_original_body_and_accepts_a_rotating_signature() {
        let body = br#"{"test":true}"#;
        let secret = "whsec_fixture";
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(b"500.");
        mac.update(body);
        let valid = hex::encode(mac.finalize().into_bytes());
        let sig = format!("t=500,v0={valid},v1={},v1={valid}", "1".repeat(64));
        assert!(verify_signature(secret, &sig, body, 799));
        assert!(!verify_signature(secret, &sig, body, 801));
        assert!(!verify_signature(secret, &sig, b"{}", 500));
        assert!(!verify_signature(
            secret,
            &format!("{sig},t=500"),
            body,
            500
        ));
        assert!(!verify_signature("whsec_other", &sig, body, 500));
    }
}
