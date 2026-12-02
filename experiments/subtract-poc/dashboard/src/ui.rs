use std::fmt::Write as _;

use laravel::axum::http::header;
use laravel::axum::response::Html;
use laravel::prelude::*;
use uuid::Uuid;

use crate::{
    accounts::Account,
    billing::CHECKOUT_NONCE,
    computers::{Computer, Device},
    settings::Settings,
};

const CSP: &str = "default-src 'none'; style-src 'self'; script-src 'self'; form-action 'self' https://checkout.stripe.com; frame-ancestors 'none'; base-uri 'none'";

pub(crate) async fn stylesheet() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("dashboard.css"),
    )
}

pub(crate) async fn clipboard_script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("clipboard.js"),
    )
}

pub(crate) fn redirect(url: impl Into<String>) -> Redirect {
    Redirect::to(url)
        .status(303)
        .with_header(header::CACHE_CONTROL, "no-store")
}

pub(crate) fn sign_in() -> Response {
    page(
        "Sign in",
        None,
        r#"
<section class="sign-in">
  <h1>Subtract</h1>
  <a class="button primary" href="/auth/google">Continue with Google</a>
</section>"#,
    )
}

pub(crate) fn home(
    session: &Session,
    settings: &Settings,
    account: &Account,
    computers: &[Computer],
    accepting: bool,
) -> Response {
    let csrf = csrf(session);
    let download = if settings.has_mac_preview() {
        r#"<a class="button" href="/download/macos" title="Ad hoc signed Apple Silicon build">Download Mac preview</a>"#
    } else if settings.mac_download.is_some() {
        r#"<a class="button" href="/download/macos">Download for Mac</a>"#
    } else {
        ""
    };
    let mut body = format!(r#"<div class="section-title"><h1>Computers</h1>{download}</div>"#);
    if computers.is_empty() {
        body.push_str(r#"<p class="empty">You have no computers yet.</p>"#);
    } else {
        body.push_str(r#"<ul class="computer-list">"#);
        for computer in computers {
            let Computer { id, name, size, .. } = computer;
            let _ = write!(
                body,
                r#"<li><a href="/computers/{id}"><span><strong>{}</strong><small>{}</small></span><span class="status">{}</span></a></li>"#,
                escape(name),
                size_spec(size),
                computer_status(computer)
            );
        }
        body.push_str("</ul>");
    }
    if accepting {
        let nonce = Uuid::new_v4();
        let _ = write!(
            body,
            r#"<section><h2>New computer</h2>
<form class="fields" method="post" action="/computers">{csrf}
<input type="hidden" name="nonce" value="{nonce}">
<label>Name <input name="name" maxlength="64" required></label>
<label>Size <select name="size">{}</select></label>
<button class="primary">Create computer</button>
</form></section>"#,
            sizes("small")
        );
    } else {
        body.push_str(r#"<p role="status">The Subtract beta is paused.</p>"#);
    }
    if settings.stripe.is_some() {
        body.push_str(&billing(session, account, &csrf, accepting));
    }
    page("Computers", Some((&account.email, &csrf)), &body)
}

fn billing(session: &Session, account: &Account, csrf: &str, accepting: bool) -> String {
    let status = account.subscription.as_deref();
    let label = match status {
        Some("active") => "Active",
        Some("trialing") => "Trialing",
        Some("past_due") => "Past due",
        Some("unpaid") => "Unpaid",
        Some("incomplete") => "Incomplete",
        Some("incomplete_expired") => "Expired",
        Some("paused") => "Paused",
        Some("canceled") => "Canceled",
        Some(_) => "Pending",
        None => "No subscription",
    };
    let checkout = if accepting && matches!(status, None | Some("canceled" | "incomplete_expired"))
    {
        if session.get::<Uuid>(CHECKOUT_NONCE).is_none() {
            session.put(CHECKOUT_NONCE, Uuid::new_v4());
        }
        format!(
            r#"<form method="post" action="/billing/checkout">{csrf}<button>Open test checkout</button></form>"#
        )
    } else {
        session.forget(CHECKOUT_NONCE);
        String::new()
    };
    format!(
        r#"<section><div class="section-title"><div><h2>Test billing</h2><p>{label}</p></div>{checkout}</div></section>"#
    )
}

pub(crate) fn computer(
    session: &Session,
    account: &Account,
    computer: &Computer,
    devices: &[Device],
    accepting: bool,
) -> Response {
    let csrf = csrf(session);
    let Computer {
        id,
        name,
        size,
        desired,
        message,
        ..
    } = computer;
    let mut body = format!(
        r#"<div class="section-title"><div><h1>{}</h1><p>{} · {}</p></div>
<a class="button" href="/computers/{id}">Refresh</a></div>"#,
        escape(name),
        size_spec(size),
        computer_status(computer)
    );
    if let Some(message) = message.as_ref().filter(|_| computer.current) {
        let _ = write!(body, r#"<p role="status">{}</p>"#, escape(message));
    }
    if desired == "running" || accepting {
        let (state, action) = if desired == "running" {
            ("stopped", "Stop")
        } else {
            ("running", "Start")
        };
        let _ = write!(
            body,
            r#"<form method="post" action="/computers/{id}/state">{csrf}<button name="state" value="{state}">{action}</button></form>"#
        );
    }
    if accepting {
        let _ = write!(
            body,
            r#"<section><h2>Size</h2>
<form class="fields" method="post" action="/computers/{id}/size">{csrf}
<label>Computer size <select name="size">{}</select></label><button>Resize</button>
</form></section>"#,
            sizes(size)
        );
    }
    body.push_str("<section><h2>Mac devices</h2>");
    if devices.is_empty() {
        body.push_str(r#"<p>No devices paired.</p>"#);
    } else {
        body.push_str(&device_list(computer, devices, &csrf, accepting));
    }
    if accepting {
        let _ = write!(
            body,
            r#"<form class="fields" method="post" action="/computers/{id}/devices">{csrf}
<label>Device code <input name="key" maxlength="72" required placeholder="nodekey:…" autocomplete="off" spellcheck="false"></label>
<button>Pair device</button></form>
<p>Copy the device code from the Subtract Mac app.</p>"#
        );
    }
    body.push_str("</section>");
    page(name, Some((&account.email, &csrf)), &body)
}

fn device_list(computer: &Computer, devices: &[Device], csrf: &str, accepting: bool) -> String {
    let id = computer.id;
    let mut html = String::from(r#"<ul class="device-list">"#);
    for device in devices {
        let Device {
            id: device_id,
            key,
            revision,
        } = device;
        let suffix = key.get(key.len().saturating_sub(8)..).unwrap_or(key);
        let activation = if accepting && computer.activation_ready(*revision) {
            format!(
                r#"<a class="button" href="/computers/{id}/devices/{device_id}/activation">Show activation</a>"#
            )
        } else if accepting && computer.desired == "running" {
            String::from(r#"<span class="status">Pairing pending</span>"#)
        } else {
            String::new()
        };
        let _ = write!(
            html,
            r#"<li><code>…{}</code><div class="actions">{activation}
<form method="post" action="/computers/{id}/devices/{device_id}/revoke">{csrf}<button>Revoke</button></form>
</div></li>"#,
            escape(suffix)
        );
    }
    html.push_str("</ul>");
    html
}

pub(crate) fn activation(computer: Uuid, code: &str) -> Response {
    page(
        "Mac activation",
        None,
        &format!(
            r#"<a class="button" href="/computers/{computer}">Back to computer</a>
<section><h1>Mac activation</h1>
<p>Paste this activation into the Mac app that generated the device code.</p>
<label for="activation">Activation code</label>
<textarea id="activation" rows="5" readonly spellcheck="false">{}</textarea>
<button type="button" id="copy" hidden>Copy activation</button>
<p id="copy-status" role="status"></p>
<script src="/clipboard.js" defer></script></section>"#,
            escape(code)
        ),
    )
}

fn page(title: &str, user: Option<(&str, &str)>, body: &str) -> Response {
    let nav = user.map_or_else(String::new, |(email, csrf)| {
        format!(r#"<header><nav aria-label="Account"><a class="wordmark" href="/">Subtract</a>
<div class="actions"><span>{}</span><form method="post" action="/sign-out">{csrf}<button>Sign out</button></form></div></nav></header>"#, escape(email))
    });
    let title = escape(title);
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Html(format!(r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} · Subtract</title><link href="/dashboard.css" rel="stylesheet"></head>
<body>{nav}<main>{body}</main></body></html>"#)),
    ).into_response()
}

fn csrf(session: &Session) -> String {
    format!(
        r#"<input type="hidden" name="_token" value="{}">"#,
        escape(&session.token())
    )
}

fn sizes(current: &str) -> String {
    ["small", "large"]
        .map(|size| {
            let selected = if size == current { " selected" } else { "" };
            format!(
                r#"<option value="{size}"{selected}>{}</option>"#,
                size_spec(size)
            )
        })
        .concat()
}

fn size_spec(size: &str) -> &'static str {
    match size {
        "large" => "Large · 4 vCPU / 16 GB",
        _ => "Small · 1 vCPU / 2 GB",
    }
}

fn computer_status(computer: &Computer) -> &'static str {
    match (
        computer.current,
        computer.observed.as_str(),
        computer.desired.as_str(),
    ) {
        (false, "running", "running")
            if computer.observed_size.as_deref() != Some(computer.size.as_str()) =>
        {
            "Resize requested"
        }
        (false, _, "stopped") => "Stop requested",
        (false, "stopped", "running") => "Start requested",
        (_, observed, _) => match observed {
            "waiting_capacity" => "Waiting for capacity",
            "starting" => "Starting",
            "running" => "Running",
            "stopping" => "Stopping",
            "stopped" => "Stopped",
            "resizing" => "Resizing",
            "error" => "Needs attention",
            _ => "Pending",
        },
    }
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(c),
        }
    }
    escaped
}
