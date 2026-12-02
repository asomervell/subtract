use std::{
    env,
    time::{SystemTime, UNIX_EPOCH},
};

use hmac::{Hmac, Mac};
use laravel::auth::social::{self, Provider};
use laravel::db::sqlx::{self, PgPool};
use laravel::http::client;
use laravel::testing::{TestResponse, prelude::*};
use serde_json::{Value, json};
use sha2::Sha256;
use url::Url;
use uuid::Uuid;

use crate::{
    application,
    settings::{Settings, Stripe},
};

const USER_A: &str = "alpha@example.invalid";
const USER_B: &str = "beta@example.invalid";
const SECRET: &str = "whsec_fixture";

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database initialized with schema.sql and the dashboard role"]
async fn dashboard_journey() {
    let dashboard_url =
        env::var("TEST_DATABASE_URL").expect("set TEST_DATABASE_URL to the dashboard role");
    let admin_url = env::var("TEST_ADMIN_DATABASE_URL")
        .expect("set TEST_ADMIN_DATABASE_URL to the fixture administrator");
    let admin = PgPool::connect(&admin_url).await.unwrap();
    let filename =
        std::env::temp_dir().join(format!("subtract-dashboard-fixture-{}.zip", Uuid::new_v4()));
    std::fs::write(&filename, b"local ZIP fixture").unwrap();
    let app = application(Settings {
        origin: Url::parse("http://localhost").unwrap(),
        beta_emails: [USER_A.to_owned(), USER_B.to_owned()].into(),
        mac_download: Some(filename.clone()),
        stripe: Some(Stripe {
            client: client::Client::new(),
            secret_key: "sk_test_fixture".into(),
            webhook_secret: SECRET.into(),
            price_id: "price_fixture".into(),
        }),
    })
    .for_testing(env!("CARGO_MANIFEST_DIR"))
    .with_env("DATABASE_URL", dashboard_url)
    .create();

    app.get("/healthz").await.assert_ok();
    app.get("/")
        .await
        .assert_ok()
        .assert_see("Continue with Google");
    app.get("/download/macos").await.assert_status(401);
    app.scope(async || {
        assert_denied(&app).await;
        let owner = login(&app, USER_A).await;
        let stranger = login(&app, USER_B).await;
        let page = app.get("/").with_cookies_from(&owner).await;
        page.assert_ok()
            .assert_see("You have no computers yet.")
            .assert_see("Download for Mac");
        app.get("/download/macos")
            .with_cookies_from(&owner)
            .await
            .assert_ok()
            .assert_header_contains("content-disposition", "Subtract-Team-Pilot.zip")
            .assert_header("cache-control", "no-store");
        let nonce = Uuid::new_v4().to_string();
        let form = [
            ("_token", csrf(&page)),
            ("name", "Grok & <Terminal>"),
            ("size", "small"),
            ("nonce", &nonce),
        ];
        let created = app
            .post("/computers")
            .with_cookies_from(&owner)
            .header("sec-fetch-site", "none")
            .form(form)
            .await;
        created.assert_status(303);
        let computer = created.header("location").unwrap();
        let id = Uuid::parse_str(computer.rsplit('/').next().unwrap()).unwrap();
        app.post("/computers")
            .with_cookies_from(&owner)
            .form(form)
            .await
            .assert_status(303)
            .assert_header("location", computer);
        app.get(computer)
            .with_cookies_from(&stranger)
            .await
            .assert_status(404);
        let view = app.get(computer).with_cookies_from(&owner).await;
        view.assert_ok()
            .assert_see_html("Grok &amp; &lt;Terminal&gt;")
            .assert_see("Pending");
        let history = app.get("/").with_cookies_from(&stranger).await;
        history.assert_ok().assert_see("You have no computers yet.");

        app.post(format!("{computer}/state"))
            .with_cookies_from(&owner)
            .header("sec-fetch-site", "cross-site")
            .form([("state", "stopped")])
            .await
            .assert_status(419);
        app.post(format!("{computer}/size"))
            .with_cookies_from(&owner)
            .form([("_token", csrf(&view)), ("size", "large")])
            .await
            .assert_status(303);
        app.get(computer)
            .with_cookies_from(&owner)
            .await
            .assert_ok()
            .assert_see("4 vCPU / 16 GB");
        assert_pairing(&app, &owner, &stranger, csrf(&view), &admin, computer, id).await;
        assert_billing(&app, &owner, csrf(&page), &admin).await;
        assert_freeze(&app, &owner, csrf(&view), &admin, computer).await;

        let signed_out = app
            .post("/sign-out")
            .with_cookies_from(&owner)
            .form([("_token", csrf(&page))])
            .await;
        signed_out.assert_status(303);
        app.get(computer)
            .with_cookies_from(&owner)
            .await
            .assert_status(401);
    })
    .await;
    std::fs::remove_file(filename).unwrap();
}

async fn login(app: &Application, email: &str) -> TestResponse {
    let _provider = social::fake().with(
        Provider::GOOGLE,
        social::User::fake(Uuid::new_v4().to_string()).verified_email(email),
    );
    let callback = app.get("/auth/google/callback").await;
    callback.assert_status(303);
    callback
}

async fn assert_denied(app: &Application) {
    {
        let _provider = social::fake().with(
            Provider::GOOGLE,
            social::User::fake("unknown").verified_email("unknown@example.invalid"),
        );
        app.get("/auth/google/callback").await.assert_status(403);
    }
    let _provider = social::fake().with(
        Provider::GOOGLE,
        social::User::fake("unverified").unverified_email(USER_A),
    );
    app.get("/auth/google/callback").await.assert_status(403);
}

async fn assert_pairing(
    app: &Application,
    owner: &TestResponse,
    stranger: &TestResponse,
    token: &str,
    admin: &PgPool,
    computer: &str,
    id: Uuid,
) {
    let device_key = format!("nodekey:{}", "a".repeat(64));
    let device_route = format!("{computer}/devices");
    for _ in 0..2 {
        app.post(&device_route)
            .with_cookies_from(owner)
            .form([("_token", token), ("key", &device_key)])
            .await
            .assert_status(303);
    }
    let (device, revision) = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT id, revision FROM computer_devices WHERE computer_id = $1",
    )
    .bind(id)
    .fetch_one(admin)
    .await
    .unwrap();
    assert_eq!(revision, 1);
    let activation = format!("{device_route}/{device}/activation");
    app.get(&activation)
        .with_cookies_from(owner)
        .await
        .assert_status(409);
    app.get(computer)
        .with_cookies_from(owner)
        .await
        .assert_ok()
        .assert_see("Pairing pending");

    sqlx::query(
        "UPDATE computers SET observed_generation = generation, observed_state = 'running',
                observed_size = desired_size, tailcat_address = 'tc_somefixtureaddress0000000',
                applied_connection_revision = connection_revision WHERE id = $1",
    )
    .bind(id)
    .execute(admin)
    .await
    .unwrap();

    app.get(&activation)
        .with_cookies_from(stranger)
        .await
        .assert_status(404);
    app.get(&activation)
        .with_cookies_from(owner)
        .await
        .assert_ok()
        .assert_see("swp2_")
        .assert_header("cache-control", "no-store");
    let revoke = format!("{device_route}/{device}/revoke");
    for _ in 0..2 {
        app.post(&revoke)
            .with_cookies_from(owner)
            .form([("_token", token)])
            .await
            .assert_status(303);
    }
    let (revision, revoked) = sqlx::query_as::<_, (i64, bool)>(
        "SELECT revision, revoked_at IS NOT NULL FROM computer_devices WHERE id = $1",
    )
    .bind(device)
    .fetch_one(admin)
    .await
    .unwrap();
    assert_eq!((revision, revoked), (2, true));
    app.get(&activation)
        .with_cookies_from(owner)
        .await
        .assert_status(404);
}

async fn assert_billing(app: &Application, owner: &TestResponse, token: &str, admin: &PgPool) {
    let event = format!("evt_{}", Uuid::new_v4().simple());
    let customer = format!("cus_{}", Uuid::new_v4().simple());
    let account = owner
        .session("subtract_account")
        .and_then(Value::as_str)
        .unwrap();
    let stripe = client::fake()
        .with(
            "api.stripe.com/v1/checkout/sessions",
            json!({"livemode": false, "url": "https://checkout.stripe.com/c/pay/cs_test_fixture"}),
        )
        .with(
            "api.stripe.com/v1/subscriptions*",
            json!({ "data": [{
                "status": "active", "created": 123, "livemode": false, "customer": customer,
                "metadata": {"subtract_poc_account": account}
            }]}),
        )
        .prevent_stray_requests();
    app.post("/billing/checkout")
        .with_cookies_from(owner)
        .form([("_token", token)])
        .await
        .assert_status(303)
        .assert_header(
            "location",
            "https://checkout.stripe.com/c/pay/cs_test_fixture",
        );
    let body = json!({"id": event, "type": "checkout.session.completed", "livemode": false, "data": {
        "object": { "mode": "subscription", "customer": customer, "client_reference_id": account }
    }}).to_string();
    let signature = stripe_signature(&body);
    app.post("/stripe/webhook")
        .body(body.clone())
        .header("content-type", "application/json")
        .header("stripe-signature", "t=1,v1=0")
        .await
        .assert_status(400);
    for _ in 0..2 {
        app.post("/stripe/webhook")
            .body(body.clone())
            .header("content-type", "application/json")
            .header("stripe-signature", &signature)
            .await
            .assert_status(204);
    }
    stripe.assert_sent_count(2);
    let status = sqlx::query_scalar::<_, String>(
        "SELECT stripe_subscription_status FROM accounts WHERE id = $1",
    )
    .bind(Uuid::parse_str(account).unwrap())
    .fetch_one(admin)
    .await
    .unwrap();
    assert_eq!(status, "active");
}

async fn assert_freeze(
    app: &Application,
    owner: &TestResponse,
    token: &str,
    admin: &PgPool,
    computer: &str,
) {
    sqlx::query("UPDATE poc_control SET accepting = false WHERE singleton")
        .execute(admin)
        .await
        .unwrap();
    let nonce = Uuid::new_v4().to_string();
    app.post("/computers")
        .with_cookies_from(owner)
        .form([
            ("_token", token),
            ("name", "Frozen"),
            ("nonce", &nonce),
            ("size", "small"),
        ])
        .await
        .assert_status(503);
    app.post(format!("{computer}/size"))
        .with_cookies_from(owner)
        .form([("_token", token), ("size", "small")])
        .await
        .assert_status(503);
    app.post(format!("{computer}/state"))
        .with_cookies_from(owner)
        .form([("_token", token), ("state", "stopped")])
        .await
        .assert_status(303);
    app.post(format!("{computer}/state"))
        .with_cookies_from(owner)
        .form([("_token", token), ("state", "running")])
        .await
        .assert_status(503);
    sqlx::query("UPDATE poc_control SET accepting = true WHERE singleton")
        .execute(admin)
        .await
        .unwrap();
}

fn stripe_signature(body: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
    mac.update(format!("{now}.{body}").as_bytes());
    format!("t={now},v1={}", hex::encode(mac.finalize().into_bytes()))
}

fn csrf(response: &TestResponse) -> &str {
    response.session("_token").and_then(Value::as_str).unwrap()
}
