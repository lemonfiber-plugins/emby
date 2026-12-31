//! Talking to Emby, the media server, which lemonfiber holds an administrator's account
//! on rather than a key.

use std::sync::Arc;
use std::time::Duration;

use adapter_kit_jellyfin::client::{Dialect, Server};
use lemonfiber_adapter_kit::signing::{CountedBy, Limits};
use lemonfiber_ports::http::Http;
use lemonfiber_ports::service::ClosedBy;
use serde::Deserialize;

use crate::credential::Holding;
use crate::shape::an_account;

pub(crate) use adapter_kit_jellyfin::client::{item_type, moment, Opened, SETUP_DEVICE, SIGN_IN};

mod configured;
mod declared;
mod encrypting;
mod furnishing;
pub(crate) mod household;
mod item;
mod keys;
mod library;
mod members;
mod rating;
mod recounting;
mod replacing;
mod screening;
mod seen;
pub(crate) mod serving;
mod setup;
pub(crate) mod tuning;
mod upkeep;

pub use declared::presented;
pub use recounting::Happenings;

/// What every failure is blamed on.
pub const SERVICE: &str = "emby";

const SIGNING_IN_HEADER: &str = "X-Emby-Authorization";

const TOKEN_HEADER: &str = "X-Emby-Token";

/// What Emby says in words of its own: a sign-in's device in its `X-Emby-Authorization`
/// header and a session's token alone in `X-Emby-Token`, an account by thirty-two hex
/// digits, and that it answers once its public information names it and its version.
pub struct Speaking;

impl Dialect for Speaking {
    const SERVICE: &str = SERVICE;
    const NAME: &str = "Emby";
    const LIMITS: Limits = Limits {
        shuts_out_at: 4,
        counted_by: CountedBy::Account,
        counts_for: None,
        forgets_once_taken: true,
        at_once: 1,
        shut_for: Duration::from_secs(130),
        rates: &[],
    };
    const SIGNING_IN_HEADER: &str = SIGNING_IN_HEADER;
    const TOKEN_HEADER: &str = TOKEN_HEADER;

    fn signing_in(device: &str) -> String {
        format!(
            r#"Emby Client="lemonfiber", Device="lemonfiber", DeviceId="{device}", Version="1""#
        )
    }

    fn carrying(token: &str) -> String {
        token.to_owned()
    }

    fn an_account(id: &str) -> bool {
        an_account(id)
    }

    fn answering(body: &str) -> bool {
        serde_json::from_str::<PublicInfo>(body)
            .is_ok_and(|info| !info.id.is_empty() && !info.version.is_empty())
    }

    fn closed_by(said: &str) -> ClosedBy {
        if said.contains(LOCKED_OUT) {
            ClosedBy::Locked
        } else if said.contains(SWITCHED_OFF) {
            ClosedBy::SwitchedOff
        } else {
            ClosedBy::NotTold
        }
    }

    fn opens(by: ClosedBy) -> &'static str {
        match by {
            ClosedBy::Locked => {
                "Wrong passwords locked the account in Emby. It opens by itself within about two \
                 minutes: wait, then run this again."
            }
            ClosedBy::SwitchedOff => "An administrator switches it on in Emby itself, under Users.",
            ClosedBy::NotTold => {
                "If wrong passwords locked the account, it opens by itself within about two \
                 minutes: wait, then run this again. If it stays closed, an administrator \
                 switches it on in Emby itself, under Users."
            }
        }
    }
}

/// What Emby says of an account it locked after wrong passwords.
const LOCKED_OUT: &str = "temporarily locked out";

/// What Emby says of an account that is switched off, to the right password alone.
const SWITCHED_OFF: &str = "account has been disabled";

#[derive(Deserialize)]
struct PublicInfo {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Version", default)]
    version: String,
}

/// The family's client, speaking Emby's words.
type Family = Server<Speaking>;

/// A client for one Emby, signing in as the administrator whose credential `held`
/// supplies: the family's client, with what Emby alone keeps beside it.
pub struct Emby {
    server: Family,
    internal_tls: Option<lemonfiber_pinned::Https>,
    recounter: std::sync::OnceLock<lemonfiber_adapter_kit::recounting::Recounter>,
    tried: Option<adapter_kit_jellyfin::opening::Notes>,
    inviting: Option<adapter_kit_jellyfin::inviting::Inviting>,
}

impl std::ops::Deref for Emby {
    type Target = Family;

    fn deref(&self) -> &Family {
        &self.server
    }
}

impl Emby {
    /// The Emby reached at `base` over `http`, signed in to with what `held` supplies.
    #[must_use]
    pub fn new(http: Arc<dyn Http>, base: impl Into<String>, held: Arc<dyn Holding>) -> Self {
        let base = base.into();
        Self {
            internal_tls: encrypting::internal_tls(&base),
            server: Server::new(http, base, held),
            recounter: std::sync::OnceLock::new(),
            tried: None,
            inviting: None,
        }
    }

    /// The same, noting beneath `configuration` each account it makes until it holds its
    /// password.
    #[must_use]
    pub fn inviting_beneath(self, configuration: &std::path::Path) -> Self {
        Self {
            inviting: Some(adapter_kit_jellyfin::inviting::Inviting::in_directory(
                configuration,
            )),
            ..self
        }
    }

    /// Put an account whose making was cut off right, for as long as this runs, saying
    /// through `narrator` what was left of one.
    pub async fn putting_right(
        self: Arc<Self>,
        narrator: Arc<dyn lemonfiber_ports::narration::Narrator>,
    ) {
        if let Some(inviting) = &self.inviting {
            inviting.put_right(self.as_ref(), narrator.as_ref()).await;
        }
    }

    /// The same, reaching Emby's internal TLS port at `at` in place of its own host at
    /// the port it declares.
    #[must_use]
    pub fn with_internal_tls(self, at: lemonfiber_pinned::Https) -> Self {
        Self {
            internal_tls: Some(at),
            ..self
        }
    }
}
