//! What this adapter says it is, and the kit that serves its contracts.

use std::path::Path;
use std::sync::Arc;

use lemonfiber_adapter_kit::members::Asking;
use lemonfiber_adapter_kit::recounting::Recounter;
use lemonfiber_adapter_kit::{Kit, Readiness};
use lemonfiber_contract::adapter::{About, Release, Statement};
use lemonfiber_contract::capabilities::{identity, media};
use lemonfiber_contract::Spoken;
use lemonfiber_ports::narration::Narrator;

use crate::emby::{household, presented, serving, tuning, Emby, Happenings, SERVICE};

/// Where Emby answers, by its service id and the port it listens on.
pub const ADDRESS: &str = "http://emby:8096";

/// The upstream this adapter fronts, as its project names itself.
pub const UPSTREAM: &str = "Emby Server";

include!(concat!(env!("OUT_DIR"), "/fronted.rs"));

/// The minor of `media.serve` this adapter knows every operation and field up to.
const MEDIA_SERVE_MINOR: u32 = 10;

/// The minor of `identity.source` this adapter knows every operation and field up to.
const IDENTITY_SOURCE_MINOR: u32 = 5;

/// Each contract this adapter speaks, without the operations it refuses whatever is asked, and
/// with those the recorded Emby cannot show.
const SPEAKS: &[Spoken] = &[
    media::serve::speaking(MEDIA_SERVE_MINOR)
        .without(serving::WITHHELD)
        .unshown(tuning::UNSHOWN),
    identity::source::speaking(IDENTITY_SOURCE_MINOR).without(household::WITHHELD),
];

/// What this adapter states of itself: what it speaks and offers, and the release it supports.
fn statement() -> Statement {
    Statement {
        speaks: SPEAKS,
        upstream: UPSTREAM,
        releases: vec![Release {
            version: RELEASE.to_owned(),
            digest: DIGEST.to_owned(),
        }],
    }
}

/// What this adapter says it is.
#[must_use]
pub fn about() -> About {
    statement().about()
}

/// Both contracts, served from `emby` under `key`, ready while Emby answers, and the
/// guard's question about an item answered by asking Emby with the member's token.
#[must_use]
pub fn kit(key: String, emby: Arc<Emby>) -> Kit {
    answering(Kit::new(key, statement()), emby)
}

/// Both contracts, served from `emby` under `key`, telling the core what happened with
/// its cursor kept beneath `configuration` and what it says said to `narrator`.
#[must_use]
pub fn recounting_kit(
    key: String,
    emby: Arc<Emby>,
    configuration: &Path,
    narrator: Arc<dyn Narrator>,
) -> Kit {
    let happenings = Arc::new(Happenings(Arc::downgrade(&emby)));
    let recounter = Recounter::new(SERVICE, configuration, happenings, narrator);
    emby.recounted_by(recounter.clone());
    answering(Kit::new(key, statement()).recounted_by(recounter), emby)
}

/// `kit` ready while Emby answers, serving both contracts from `emby` and answering the
/// guard's question about an item by asking Emby with the member's token.
fn answering(kit: Kit, emby: Arc<Emby>) -> Kit {
    let asked = Arc::clone(&emby);
    let ready: Readiness = Arc::new(move || {
        let asked = Arc::clone(&asked);
        Box::pin(async move { asked.answers().await })
    });
    let members = Arc::clone(&emby);
    let asking: Asking = Arc::new(move |space, item, token| {
        let members = Arc::clone(&members);
        Box::pin(async move { members.may(&space, &item, &token).await })
    });
    kit.ready_when(ready)
        .asked_by_members(presented(), asking)
        .serving(media::serve::served(Arc::clone(&emby)))
        .serving(identity::source::served(emby))
}

#[cfg(test)]
mod tests;
