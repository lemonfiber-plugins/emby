//! An Emby holding one account, whose policy it changes well or badly.

use std::sync::{Arc, Mutex, PoisonError};

use lemonfiber_fixtures::http::Fake;
use lemonfiber_ports::http::{Method, Response, Unreachable};

use super::SIGNED_IN;

/// What Emby does with one change of the account's policy.
#[derive(Clone)]
pub(super) enum Takes {
    /// It says that it took it and does not hold it.
    Loses,
    /// It says that it took it and holds this policy instead.
    PutsBack(serde_json::Value),
    /// It answers this status and does not hold it.
    Answers(u16),
    /// It does not answer and does not hold it.
    Silent,
}

/// An Emby whose account reads as `account`, which does with each change of its policy what
/// `takes` says in turn, and keeps every one after those.
pub(super) fn changing(account: &str, takes: Vec<Takes>) -> Arc<Fake> {
    let account: serde_json::Value = serde_json::from_str(account).unwrap_or_default();
    let policy = account.get("Policy").cloned().unwrap_or_default();
    let held = Mutex::new((policy, takes.into_iter()));
    Fake::handing(move |request| {
        let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
        let answered = if request.url.ends_with("/Users/AuthenticateByName") {
            Some((200, SIGNED_IN.to_owned()))
        } else if request.method == Method::Post {
            let asked = request.body.as_deref().unwrap_or_default();
            let asked = serde_json::from_str(asked).unwrap_or_default();
            let (keeps, status) = match held.1.next() {
                None => (Some(asked), Some(204)),
                Some(Takes::Loses) => (None, Some(204)),
                Some(Takes::PutsBack(older)) => (Some(older), Some(204)),
                Some(Takes::Answers(status)) => (None, Some(status)),
                Some(Takes::Silent) => (None, None),
            };
            if let Some(keeps) = keeps {
                held.0 = keeps;
            }
            status.map(|status| (status, String::new()))
        } else {
            let account = serde_json::json!({ "Name": "Bo", "Policy": held.0 });
            Some((200, account.to_string()))
        };
        Box::pin(async move {
            answered
                .map(|(status, body)| Response {
                    status,
                    headers: Vec::new(),
                    body,
                })
                .ok_or(Unreachable {
                    url: request.url,
                    reason: "gone".to_owned(),
                    attempts: 1,
                    connected: true,
                    timed_out: false,
                })
        })
    })
}

/// Every policy `fake` was asked to keep.
pub(super) fn kept(fake: &Fake) -> Vec<serde_json::Value> {
    fake.requests()
        .into_iter()
        .filter(|request| request.url.ends_with("/Policy"))
        .filter_map(|request| serde_json::from_str(&request.body?).ok())
        .collect()
}
