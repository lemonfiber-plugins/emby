//! A password put on an account in place of its own, and a lock taken off one.
//!
//! Emby sets a password in one step, whatever the account is, so nothing is taken from it
//! first: cut off after that step, it opens with the new password alone or is as shut as it
//! was, and the same reset again finishes it.
//!
//! Emby may let a sign-in with the password before in while the new one is set, so that is set
//! until no session of the account is left. Emby lists one person for each device, so a session
//! of theirs behind somebody else's on a shared device is not listed, which is why the password
//! is set once more after nothing is.

use std::time::Duration;

use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{ClosedBy, Failure, HoldAside, Household as _, Signed};

use super::policy::{self, Edit};
use super::{whoever, PolicyResource, UserResource};
use crate::emby::{Emby, Family};
use crate::shape::an_account;

/// The device a new password is proved from.
const PROVING_DEVICE: &str = "lemonfiber-reset";

/// How often a new password is set before a session that stays open is told.
const PASSWORDS: usize = 10;

/// How long after one look at the open sessions the next one is.
const LOOKS_APART: Duration = Duration::from_millis(500);

/// How often a new password is proved where somebody else's wrong ones lock the account.
const PROOFS: usize = 3;

const STILL_OPEN: &str = "the new password is set, and a session of theirs may still be open, so \
     run it again";

const LOCKED_AGAIN: &str = "the new password is set, and somebody's wrong passwords keep the \
     account locked for a short while, so run it again";

const ELSEWHERE: &str = "the account is signed in by another service, so its password is not \
     kept at Emby";

const OUR_OWN: &str = "that is the account lemonfiber itself signs in to Emby with";

const NOT_OWED: &str = "the account administers Emby, and nothing was changed";

const NOT_PROVEN: &str = "Emby refused the new password at a sign-in, as it also does outside \
     the hours an account may be used, so the account is switched off";

const STILL_ON: &str = "Emby refused the new password at a sign-in, and the account was not \
     switched off again";

/// The account `id`, as Emby holds it.
pub(super) async fn held(emby: &Emby, id: &str) -> Result<UserResource, Failure> {
    if !an_account(id) {
        return Err(emby.misshapen("an account"));
    }
    let response = emby
        .as_admin(Method::Get, &format!("/Users/{id}"), None)
        .await?;
    emby.endpoint()
        .decode(&response, "the account could not be read")
}

/// Give the account `id` `password`, and the administrator's right where it is `owed`.
pub(super) async fn reset(
    emby: &Emby,
    id: &str,
    password: &str,
    owed: bool,
) -> Result<(), Failure> {
    if password.is_empty() {
        return Err(emby.endpoint().refused_itself(super::NO_PASSWORD));
    }
    let account = held(emby, id).await?;
    let policy = account.policy.as_ref();
    if policy.is_some_and(PolicyResource::signed_in_elsewhere) {
        return Err(Family::unsupported(ELSEWHERE));
    }
    if account.name.to_lowercase() == emby.credential()?.username.to_lowercase() {
        return Err(emby.endpoint().refused_itself(OUR_OWN));
    }
    let administers = policy.is_some_and(|policy| policy.administrator);
    if administers && !owed {
        return Err(emby.endpoint().refused_itself(NOT_OWED));
    }
    emby.untried(id)?;
    given(emby, id, &account, password).await?;
    if owed && !administers {
        policy::rewritten(emby, id, &Edit::Promote).await?;
    }
    Ok(())
}

/// Have `account`, the one `id` names, open with `password` alone, every session it had ended,
/// and prove it.
pub(super) async fn given(
    emby: &Emby,
    id: &str,
    account: &UserResource,
    password: &str,
) -> Result<(), Failure> {
    put_out(emby, id, password).await?;
    policy::rewritten(emby, id, &Edit::Open).await?;
    proved(emby, account, password).await
}

/// Set the password of the account `id` until no session of it is left, and once more after
/// that.
async fn put_out(emby: &Emby, id: &str, password: &str) -> Result<(), Failure> {
    let mut left = true;
    for _ in 0..PASSWORDS {
        worded(emby, id, password).await?;
        let before = std::mem::replace(&mut left, listed(emby, id).await?);
        if !before && !left {
            return Ok(());
        }
    }
    Err(emby.endpoint().refused_itself(STILL_OPEN))
}

/// Whether Emby lists a session of the account `id` at one of two looks.
async fn listed(emby: &Emby, id: &str) -> Result<bool, Failure> {
    if !emby.sessions(id).await?.is_empty() {
        return Ok(true);
    }
    tokio::time::sleep(LOOKS_APART).await;
    Ok(!emby.sessions(id).await?.is_empty())
}

/// Set the password of the account `id`, one Emby could hold.
pub(super) async fn worded(emby: &Emby, id: &str, password: &str) -> Result<(), Failure> {
    let body = serde_json::json!({ "NewPw": password }).to_string();
    let response = emby
        .as_admin(Method::Post, &format!("/Users/{id}/Password"), Some(body))
        .await?;
    emby.endpoint().expect_success(&response)
}

/// Prove that `password` opens `account`, taking off a lock somebody else's wrong passwords
/// put on it meanwhile.
async fn proved(emby: &Emby, account: &UserResource, password: &str) -> Result<(), Failure> {
    for _ in 0..PROOFS {
        match whoever(emby, &account.name, password, PROVING_DEVICE).await {
            Err(Failure::Closed { closed, .. }) if closed.by == ClosedBy::Locked => {
                policy::rewritten(emby, &account.id, &Edit::Unlock).await?;
            }
            Err(Failure::Closed { .. }) => return opened(emby, account, None).await,
            signed => return opened(emby, account, signed?).await,
        }
    }
    Err(emby.endpoint().refused_itself(LOCKED_AGAIN))
}

/// End the session `signed` that proved the password of `account`, and switch the account off
/// where there is none, save an administrator, who would lose that right by it.
async fn opened(
    emby: &Emby,
    account: &UserResource,
    signed: Option<Signed>,
) -> Result<(), Failure> {
    let Some(signed) = signed.filter(|signed| signed.id == account.id) else {
        let administers = account
            .policy
            .as_ref()
            .is_some_and(|policy| policy.administrator);
        let off = !administers
            && policy::rewritten(emby, &account.id, &Edit::Suspend)
                .await
                .is_ok();
        let said = if off { NOT_PROVEN } else { STILL_ON };
        return Err(emby.endpoint().refused_itself(said));
    };
    let leaving = Family::carried(
        &emby.request(Method::Post, "/Sessions/Logout", None),
        &signed.token,
    );
    let response = emby.endpoint().send(&leaving).await?;
    emby.endpoint().expect_success(&response)?;
    let forgetting = format!("/Devices?Id={PROVING_DEVICE}");
    let _ = emby.as_admin(Method::Delete, &forgetting, None).await;
    Ok(())
}

#[derive(serde::Deserialize)]
struct ProviderResource {
    #[serde(rename = "Id", default)]
    id: String,
}

/// Take a lock off the account `id`, where one is on it, once what was set `aside` is seen
/// to be a provider Emby names.
pub(super) async fn unhold(emby: &Emby, id: &str, aside: &HoldAside) -> Result<(), Failure> {
    let account = held(emby, id).await?;
    let response = emby.as_admin(Method::Get, "/Auth/Providers", None).await?;
    let named: Vec<ProviderResource> = emby
        .endpoint()
        .decode(&response, "what signs accounts in could not be read")?;
    if !named.iter().any(|one| one.id == aside.provider) {
        return Err(emby.endpoint().refused(&format!(
            "{} is nothing Emby names that signs accounts in by a password",
            aside.provider
        )));
    }
    if !account.policy.is_some_and(|policy| policy.locked()) {
        return Ok(());
    }
    emby.untried(id)?;
    policy::rewritten(emby, id, &Edit::Unlock).await
}
