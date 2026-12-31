use async_trait::async_trait;

use super::household::policy::{rewritten_as, Edit};
use super::household::whoever;
use super::{Emby, Family, Opened, SERVICE, SETUP_DEVICE};
use crate::credential::Credential;
use crate::credential::Credential;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{Failure, MediaServer};

const WIZARD: &str = "/Startup/Configuration";

const FIRST_USER: &str = "/Startup/User";

const REMOTE_ACCESS: &str = "/Startup/RemoteAccess";

const COMPLETE: &str = "/Startup/Complete";

const WIZARD_DONE: u16 = 401;

const NOT_SIGNED_IN: &str = "Emby did not sign in the administrator it was just set up with";

/// The language the wizard asks about, which its own answer holds while it waits.
const LANGUAGE: &str = "UICulture";

#[async_trait]
impl MediaServer for Emby {
    async fn startup_completed(&self) -> Result<bool, Failure> {
        let response = self
            .endpoint()
            .send(&self.request(Method::Get, WIZARD, None))
            .await?;
        if response.status == WIZARD_DONE {
            return Ok(true);
        }
        self.endpoint().expect_success(&response)?;
        serde_json::from_str::<serde_json::Value>(&response.body)
            .ok()
            .filter(|answer| answer.get(LANGUAGE).is_some())
            .map(|_| false)
            .ok_or_else(|| Failure::Unavailable {
                service: SERVICE.to_owned(),
            })
    }

    async fn replace_admin_password(&self, replacement: &str) -> Result<(), Failure> {
        super::replacing::replaced(self, replacement).await
    }

    async fn create_admin(&self, name: &str, password: &str) -> Result<(), Failure> {
        created(self, name, password).await
    }
}

async fn created(emby: &Emby, name: &str, password: &str) -> Result<(), Failure> {
    let waiting = emby
        .endpoint()
        .send(&emby.request(Method::Get, FIRST_USER, None))
        .await?;
    emby.endpoint().expect_success(&waiting)?;
    for (path, body) in [
        (
            FIRST_USER,
            Some(serde_json::json!({ "Name": name, "Password": password }).to_string()),
        ),
        (
            REMOTE_ACCESS,
            Some(serde_json::json!({ "EnableAutomaticPortMapping": false }).to_string()),
        ),
        (COMPLETE, None),
    ] {
        let response = emby
            .endpoint()
            .send(&emby.request(Method::Post, path, body))
            .await?;
        emby.endpoint().expect_success(&response)?;
    }
    emby.server.given(&Credential {
        username: name.to_owned(),
        password: password.to_owned(),
    });
    let session = first_session(emby, name, password).await?;
    let hidden = rewritten_as(emby, &session, &Edit::Hide).await;
    left(emby, &session).await;
    hidden
}

/// The session the administrator just made opens, before lemonfiber has written the credential
/// down that names it.
async fn first_session(emby: &Emby, name: &str, password: &str) -> Result<Opened, Failure> {
    let signed = whoever(emby, name, password, SETUP_DEVICE).await?;
    signed
        .map(|signed| Opened {
            token: signed.token,
            user: signed.id,
        })
        .ok_or_else(|| emby.endpoint().refused_itself(NOT_SIGNED_IN))
}

/// The device `session` was opened as removed, which ends the session and takes the device
/// out of those Emby shows its administrator; signing out would leave it there. Not being
/// removed undoes nothing that was done.
pub(super) async fn left(emby: &Emby, session: &Opened) {
    let leaving = Family::carried(
        &emby.request(Method::Delete, &format!("/Devices?Id={SETUP_DEVICE}"), None),
        &session.token,
    );
    let _ = emby.endpoint().send(&leaving).await;
}
