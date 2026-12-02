mod accounts;
mod billing;
mod computers;
mod settings;
mod ui;

use std::process::ExitCode;

use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;

use settings::Settings;

fn main() -> ExitCode {
    match Settings::from_env() {
        Ok(settings) => application(settings).run(),
        Err(error) => {
            eprintln!("Subtract dashboard configuration: {error}");
            ExitCode::FAILURE
        }
    }
}

fn application(settings: Settings) -> ApplicationBuilder {
    let origin = settings.origin.as_str().trim_end_matches('/').to_owned();
    Application::configure()
        .with_config(move |config, _| {
            let tls = origin.starts_with("https://");
            config.app.debug = false;
            config.app.url.clone_from(&origin);
            config.session.driver = laravel::config::session::Driver::Database;
            config.session.encrypt = true;
            config.session.secure = Some(tls);
            config.session.http_only = true;
            config.session.cookie = if tls {
                "__Host-subtract_session"
            } else {
                "subtract_session"
            }
            .into();
            config.session.path = "/".into();
            config.session.domain = None;
            if let Some(google) = config.social.clients.get_mut("google") {
                google.redirect = Some(format!("{origin}/auth/google/callback"));
            }
        })
        .with_services(move |app| {
            app.instance(settings);
        })
        .with_middleware(|middleware, _| {
            middleware.append(Throttle::per_minute(300));
        })
        .with_routing(|routing, _| {
            routing
                .health("/healthz")
                .routes(|route| {
                    route.get("/dashboard.css", ui::stylesheet);
                    route.get("/clipboard.js", ui::clipboard_script);
                    route
                        .post("/stripe/webhook", billing::webhook)
                        .middleware(LimitBody::bytes(256 * 1024));
                })
                .web(|route| {
                    route.get("/", accounts::home);
                    route.get("/auth/google", accounts::login);
                    route.get("/auth/google/callback", accounts::callback);
                    route.post("/sign-out", accounts::sign_out);
                    route.get("/download/macos", accounts::download);

                    route.post("/computers", computers::create);
                    route.get("/computers/{id}", computers::show);
                    route.post("/computers/{id}/state", computers::state);
                    route.post("/computers/{id}/size", computers::resize);
                    route.post("/computers/{id}/devices", computers::pair);
                    route.post("/computers/{id}/devices/{device}/revoke", computers::revoke);
                    route.get(
                        "/computers/{id}/devices/{device}/activation",
                        computers::activation,
                    );

                    route.post("/billing/checkout", billing::checkout);
                });
        })
}

#[cfg(test)]
mod tests;
