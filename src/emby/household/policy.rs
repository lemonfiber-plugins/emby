use super::super::{rating, Emby, Family, Opened};
use adapter_kit_jellyfin::standing::Policy;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{Allowed, Failure, Unrated};

const EVERY_LIBRARY: &str = "EnableAllFolders";

const CHOSEN_LIBRARIES: &str = "EnabledFolders";

const AGE_LIMIT: &str = "MaxParentalRating";

const UNRATED_KINDS: [&str; 10] = [
    "Movie",
    "Trailer",
    "Series",
    "Music",
    "Game",
    "Book",
    "LiveTvChannel",
    "LiveTvProgram",
    "ChannelContent",
    "Other",
];

const UNRATED: &str = "BlockUnratedItems";

const ADMINISTRATOR: &str = "IsAdministrator";

/// What Emby answers where the role is asked of the only account that has it.
const KEPT: u16 = 400;

const STILL_ADMINISTERS: &str = "the account administers Emby and is still switched on: Emby \
     did not let the role be taken from it, as it does not from the only account that has it";

const STILL_ON: &str = "the account administers Emby no more and is still switched on, so ask \
     again";

const DISABLED: &str = "IsDisabled";

const HIDDEN: &str = "IsHidden";

const WRONG_SO_FAR: &str = "InvalidLoginAttemptCount";

const LOCKED_OUT_AT: &str = "LockedOutDate";

const POLICY: &str = "Policy";

pub(in super::super) enum Edit<'a> {
    Allow(&'a Allowed),
    Claimable(&'a Allowed),
    /// Switched off, and kept, its wrong passwords forgotten: no administrator any more
    /// first, where it was one.
    Suspend,
    /// An administrator no more, and otherwise as it was.
    Demote,
    /// Switched off and hidden, as one being made is.
    Close,
    Hide,
    /// Switched on, its wrong passwords and its lock forgotten.
    Open,
    /// An administrator, and otherwise as it was.
    Promote,
    /// Its lock and its wrong passwords forgotten, and otherwise as it was.
    Unlock,
}

pub(in super::super) async fn rewritten(
    emby: &Emby,
    id: &str,
    edit: &Edit<'_>,
) -> Result<(), Failure> {
    if !crate::shape::an_account(id) {
        return Err(emby.misshapen("an account"));
    }
    let mut policy = emby.policy(id).await?;
    let administered = matches!(edit, Edit::Suspend)
        && policy.get(ADMINISTRATOR) == Some(&serde_json::Value::Bool(true));
    if administered {
        edited(&mut policy, &Edit::Demote);
        if let Some(refusal) = emby.stood(id, &policy, moving(&Edit::Demote)).await? {
            if refusal.status == KEPT {
                return Err(emby.endpoint().refused_itself(STILL_ADMINISTERS));
            }
            return emby.endpoint().expect_success(&refusal);
        }
    }
    edited(&mut policy, edit);
    let done = emby
        .stood(id, &policy, moving(edit))
        .await
        .and_then(|refusal| {
            refusal.map_or(Ok(()), |refusal| emby.endpoint().expect_success(&refusal))
        });
    done.map_err(|why| {
        if administered {
            emby.endpoint().refused(&format!("{STILL_ON}: {why}"))
        } else {
            why
        }
    })
}

/// What of an account moves by itself while `edit` is written: its count of wrong passwords,
/// and its lock where `edit` does not take that off.
const fn moving(edit: &Edit<'_>) -> &'static [&'static str] {
    match edit {
        Edit::Claimable(_) | Edit::Open | Edit::Unlock => &[WRONG_SO_FAR],
        _ => &[WRONG_SO_FAR, LOCKED_OUT_AT],
    }
}

pub(in super::super) async fn rewritten_as(
    emby: &Emby,
    session: &Opened,
    edit: &Edit<'_>,
) -> Result<(), Failure> {
    let path = format!("/Users/{}", session.user);
    let response = emby
        .endpoint()
        .send(&Family::carried(
            &emby.request(Method::Get, &path, None),
            &session.token,
        ))
        .await?;
    let held: serde_json::Value = emby
        .endpoint()
        .decode(&response, "what the account is allowed could not be read")?;
    let Some(mut policy) = held
        .get(POLICY)
        .and_then(serde_json::Value::as_object)
        .cloned()
    else {
        return Err(emby
            .endpoint()
            .refused_itself("the account carries no policy"));
    };
    edited(&mut policy, edit);
    let body = serde_json::Value::Object(policy).to_string();
    let writing = Family::carried(
        &emby.request(Method::Post, &format!("{path}/Policy"), Some(body)),
        &session.token,
    );
    let response = emby.endpoint().send(&writing).await?;
    emby.endpoint().expect_success(&response)
}

fn edited(policy: &mut Policy, edit: &Edit<'_>) {
    match edit {
        Edit::Allow(allowed) => narrowed(policy, allowed),
        Edit::Claimable(allowed) => {
            narrowed(policy, allowed);
            unlocked(policy);
            policy.insert(DISABLED.to_owned(), false.into());
        }
        Edit::Suspend => {
            policy.insert(ADMINISTRATOR.to_owned(), false.into());
            policy.insert(DISABLED.to_owned(), true.into());
            policy.insert(WRONG_SO_FAR.to_owned(), 0.into());
        }
        Edit::Demote => {
            policy.insert(ADMINISTRATOR.to_owned(), false.into());
        }
        Edit::Close => {
            policy.insert(DISABLED.to_owned(), true.into());
            policy.insert(HIDDEN.to_owned(), true.into());
        }
        Edit::Hide => {
            policy.insert(HIDDEN.to_owned(), true.into());
        }
        Edit::Open => {
            unlocked(policy);
            policy.insert(DISABLED.to_owned(), false.into());
        }
        Edit::Promote => {
            policy.insert(ADMINISTRATOR.to_owned(), true.into());
        }
        Edit::Unlock => unlocked(policy),
    }
}

fn unlocked(policy: &mut Policy) {
    policy.insert(WRONG_SO_FAR.to_owned(), 0.into());
    policy.insert(LOCKED_OUT_AT.to_owned(), 0.into());
}

fn narrowed(policy: &mut Policy, allowed: &Allowed) {
    if let Some(libraries) = &allowed.libraries {
        policy.insert(EVERY_LIBRARY.to_owned(), false.into());
        policy.insert(CHOSEN_LIBRARIES.to_owned(), libraries.clone().into());
    }
    if let Some(limit) = allowed.age_limit {
        policy.insert(AGE_LIMIT.to_owned(), rating::level(limit).into());
    }
    if let Some(unrated) = allowed.unrated {
        let kinds = match unrated {
            Unrated::HeldBack => UNRATED_KINDS.to_vec(),
            Unrated::LetThrough => Vec::new(),
        };
        policy.insert(UNRATED.to_owned(), kinds.into());
    }
}
