//! Finds and links a server as the listener does.

use std::sync::Arc;

use bathynomos_audio_core::server::Error;
use bathynomos_audio_core::server::account::{self, Account, Found, Password, sign_in};
use bathynomos_audio_core::server::keys::Keyring;
use bathynomos_kit::http;
use serde_json::{Value, json};
use ureq::SendBody;
use ureq::http::{Request, Uri};
use ureq::middleware::MiddlewareNext;

use crate::Outcome;
use crate::server::{self, Answer, serve};

/// The answers of Navidrome 0.66, where every page that it does not know is its
/// front page.
fn navidrome(request: &server::Request) -> Answer {
    let lets_in = request.query.contains("u=Ada&t=");
    let error = json!({ "code": if lets_in { 40 } else { 10 }, "message": "No" });
    let told = json!({ "status": "failed", "type": "navidrome", "error": error });
    match request.path.as_str() {
        "/rest/ping" => (200, json!({ "subsonic-response": told })),
        _ => (200, json!("<html>")),
    }
}

fn jellyfin(request: &server::Request) -> Answer {
    match request.path.as_str() {
        "/System/Info/Public" => (
            200,
            json!({ "ProductName": "Jellyfin Server", "StartupWizardCompleted": true }),
        ),
        "/Users/AuthenticateByName" => (
            200,
            json!({ "AccessToken": "key", "User": { "Id": "ada" } }),
        ),
        _ => (404, Value::Null),
    }
}

/// The only one that is there.
pub fn find(typed: &str) -> http::Result<Found> {
    let mut found = account::find(typed, &http::agent())?;
    assert_eq!(found.len(), 1);
    Ok(found.remove(0))
}

#[test]
fn a_server_is_found_whatever_its_kind() -> Outcome {
    let subsonic = serve(navidrome)?;
    match find(&format!("{subsonic}/"))? {
        Found::Subsonic(found) => {
            assert_eq!((found.address, &*found.name), (subsonic, "Navidrome"));
        }
        found => panic!("it is {}", found.name()),
    }
    let found = find(&serve(jellyfin)?)?;
    assert!(matches!(&found, Found::Jellyfin(_)));
    assert_eq!(found.name(), "Jellyfin");
    let another = find(&serve(|_| (200, json!({ "status": "ok" })))?);
    assert!(matches!(another, Err(http::Error::AnotherServer)));
    Ok(())
}

#[test]
fn every_server_of_a_machine_is_found() -> Outcome {
    let both = serve(|request| match &*request.path {
        "/rest/ping" => navidrome(request),
        _ => jellyfin(request),
    })?;
    let found = account::find(&both, &http::agent())?;
    let names: Vec<_> = found.iter().map(Found::name).collect();
    assert_eq!(names, ["Jellyfin", "Navidrome"]);
    Ok(())
}

#[test]
fn what_lets_the_listener_in_is_kept_and_never_shown() -> Outcome {
    let found = find(&serve(jellyfin)?)?;
    let account = sign_in(
        &found,
        "Ada",
        &Password("secret".to_owned()),
        &http::agent(),
    )?;
    let kept: Account = serde_json::from_str(&serde_json::to_string(&account)?)?;
    assert_eq!(kept, account);
    assert!(!format!("{account:?}").contains("key"));
    Ok(())
}

#[test]
fn a_wrong_password_is_refused() -> Outcome {
    let found = find(&serve(navidrome)?)?;
    let refused = sign_in(&found, "Ada", &Password("wrong".to_owned()), &http::agent());
    assert!(matches!(refused, Err(Error::Http(http::Error::Refused))));
    Ok(())
}

#[test]
fn a_server_is_asked_wherever_it_went() -> Outcome {
    let found = find(&serve(jellyfin)?)?;
    let password = Password("secret".to_owned());
    let account = sign_in(&found, "Ada", &password, &http::agent())?;
    let home = account.address.clone();
    let away: Uri = serve(|_| (200, json!({ "Items": [], "TotalRecordCount": 0 })))?.parse()?;
    let agent_of = move |address: &str| {
        assert_eq!(address, home);
        let away = away.authority().cloned();
        let lead = move |mut request: Request<SendBody>, next: MiddlewareNext| {
            let mut parts = request.uri().clone().into_parts();
            parts.authority.clone_from(&away);
            *request.uri_mut() = Uri::from_parts(parts).map_err(ureq::http::Error::from)?;
            next.handle(request)
        };
        http::config().middleware(lead).build().into()
    };
    let server = account.open(&Keyring::default().through(Arc::new(agent_of)));
    assert!(server.songs()?.is_empty());
    // Where the listener signed in, nothing answers that.
    assert!(account.open(&Keyring::default()).songs().is_err());
    Ok(())
}
