//! The password of the account lemonfiber signs in to Emby with, replaced and seen to hold.
//!
//! Emby may let a sign-in with the password before in while the new one is set, so that is set
//! until no other session of the account is listed, and once more after that. The new password
//! then has to open and the one before to be refused. Emby refuses either while somebody's
//! wrong passwords have the account locked, so a lock is taken off before a refusal counts. Once
//! the new one was set, a sign-in that says neither leaves it unknown which one is in force,
//! whatever kept it from saying so.

use std::time::Duration;

use adapter_kit_jellyfin::client::{Opened, ADAPTER_DEVICE};
use adapter_kit_jellyfin::playing::SESSIONS;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::Failure;
use serde::Deserialize;

use super::household::policy::{rewritten_as, Edit};
use super::{Emby, Family, SERVICE, SETUP_DEVICE};
use crate::credential::Credential;

/// How often the new password is set before a session that stays open is told.
const PASSWORDS: usize = 10;

/// How often the new password is set again where the one before still opens.
const AGAIN: usize = 3;

/// How often a password is tried where somebody else's wrong ones lock the account.
const PROOFS: usize = 3;

/// How long after one look at the open sessions the next one is.
const LOOKS_APART: Duration = Duration::from_millis(500);

const NOT_TAKEN: &str = "Emby did not take the new password at a sign-in";

const STILL_OPEN: &str = "the new password was set, and another session of the account may still \
     be open, so run it again";

const NOT_HELD: &str = "Emby still opens with the password before after the new one was set \
     several times, so the new one is not in force";

#[derive(Deserialize)]
struct Listed {
    #[serde(rename = "UserId", default)]
    user: String,
    #[serde(rename = "DeviceId", default)]
    device: String,
}

/// Replace the password in force with `replacement`.
pub(super) async fn replaced(emby: &Emby, replacement: &str) -> Result<(), Failure> {
    if replacement.is_empty() {
        return Err(emby
            .endpoint()
            .refused_itself("no replacement password was given"));
    }
    let before = emby.credential()?;
    let mut session = emby.server.signed_in(&before, SETUP_DEVICE).await?;
    let done = held_to(emby, &before, &mut session, replacement).await;
    super::setup::left(emby, &session).await;
    done
}

/// Have the account of `session`, which `before` opens, open with `password` alone, leaving in
/// `session` the one that is open.
async fn held_to(
    emby: &Emby,
    before: &Credential,
    session: &mut Opened,
    password: &str,
) -> Result<(), Failure> {
    let after = Credential {
        username: before.username.clone(),
        password: password.to_owned(),
    };
    for _ in 0..AGAIN {
        put_out(emby, &after, session).await?;
        if before.password == password {
            return Ok(());
        }
        match opened(emby, before, session).await? {
            None => return Ok(()),
            Some(old) => *session = old,
        }
    }
    Err(emby.endpoint().refused_itself(NOT_HELD))
}

/// Set the password `after` holds, which has to open, until no other session of the account is
/// left, and once more after that.
async fn put_out(emby: &Emby, after: &Credential, session: &mut Opened) -> Result<(), Failure> {
    let mut left = true;
    for _ in 0..PASSWORDS {
        changed(emby, session, &after.password).await?;
        emby.server.given(after);
        *session = opened(emby, after, session)
            .await?
            .ok_or_else(|| emby.endpoint().refused_itself(NOT_TAKEN))?;
        let before = std::mem::replace(&mut left, listed(emby, session).await?);
        if !before && !left {
            return Ok(());
        }
    }
    Err(emby.endpoint().refused_itself(STILL_OPEN))
}

async fn changed(emby: &Emby, session: &Opened, password: &str) -> Result<(), Failure> {
    let body = serde_json::json!({ "NewPw": password }).to_string();
    let path = format!("/Users/{}/Password", session.user);
    let changing = Family::carried(
        &emby.request(Method::Post, &path, Some(body)),
        &session.token,
    );
    let response = emby.endpoint().send(&changing).await?;
    emby.endpoint().expect_success(&response)
}

/// The session signing in with `credential` opens, or nothing where Emby refuses it and
/// `session` shows that the account is not locked.
async fn opened(
    emby: &Emby,
    credential: &Credential,
    session: &Opened,
) -> Result<Option<Opened>, Failure> {
    for _ in 0..PROOFS {
        let why = match emby.server.signed_in(credential, SETUP_DEVICE).await {
            Ok(signed) => return Ok(Some(signed)),
            Err(why) => why,
        };
        match locked(emby, session).await {
            Ok(false) if why.is_unauthorised() => return Ok(None),
            Ok(true) if rewritten_as(emby, session, &Edit::Unlock).await.is_ok() => {
                emby.server.ask_again(credential);
            }
            _ => break,
        }
    }
    Err(unknown())
}

/// The new password set, and whether it is in force not known.
fn unknown() -> Failure {
    Failure::Unavailable {
        service: SERVICE.to_owned(),
    }
}

/// Whether Emby holds a moment the account of `session` was locked at.
async fn locked(emby: &Emby, session: &Opened) -> Result<bool, Failure> {
    let account: serde_json::Value =
        read(emby, session, &format!("/Users/{}", session.user)).await?;
    let at = account.pointer("/Policy/LockedOutDate");
    Ok(at.and_then(serde_json::Value::as_i64).unwrap_or_default() != 0)
}

/// Whether Emby lists a session of the account of `session` on another device than the
/// adapter's own at one of two looks.
async fn listed(emby: &Emby, session: &Opened) -> Result<bool, Failure> {
    for look in 0..2 {
        if look > 0 {
            tokio::time::sleep(LOOKS_APART).await;
        }
        let sessions: Vec<Listed> = read(emby, session, SESSIONS).await?;
        let is_another = |one: &Listed| {
            one.user == session.user
                && ![ADAPTER_DEVICE, SETUP_DEVICE].contains(&one.device.as_str())
        };
        if sessions.iter().any(is_another) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What `path` answers `session`.
async fn read<T: serde::de::DeserializeOwned>(
    emby: &Emby,
    session: &Opened,
    path: &str,
) -> Result<T, Failure> {
    let asking = Family::carried(&emby.request(Method::Get, path, None), &session.token);
    let response = emby.endpoint().send(&asking).await?;
    emby.endpoint().decode(
        &response,
        "the account lemonfiber signs in with could not be read",
    )
}
