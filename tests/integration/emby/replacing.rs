use std::sync::{Arc, Mutex, PoisonError};

use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_fixtures::passwords::another_password;
use lemonfiber_ports::http::{Request, Response};
use lemonfiber_ports::service::{Failure, MediaServer as _};

use super::{administrator, header, reader, ADMIN, BASE, SIGNED_IN};

/// An Emby with one administrator, whose password it keeps well or badly.
#[derive(Default)]
struct Room {
    password: String,
    /// The sessions open: token and device.
    sessions: Vec<(String, String)>,
    opened: usize,
    /// How many passwords were set.
    set: usize,
    locked_at: i64,
    /// How many passwords a session on another device outlives.
    outlives: usize,
    /// How often the password before opens although another was set.
    takes_the_old: usize,
    /// How many right passwords, once one was set, come just after wrong ones locked the
    /// account.
    relocks: usize,
    /// Whether it says that it took a password and opens with none.
    shuts: bool,
    /// Whether it answers no sign-in once a new password was set.
    dazed: bool,
    /// Whether a new password ends the session that set it as well.
    ends_every_session: bool,
}

type Shared = Arc<Mutex<Room>>;

fn seen<T>(room: &Shared, look: impl FnOnce(&mut Room) -> T) -> T {
    look(&mut room.lock().unwrap_or_else(PoisonError::into_inner))
}

fn house(room: Room) -> (Shared, Arc<Fake>) {
    let room = Arc::new(Mutex::new(Room {
        password: administrator().password,
        ..room
    }));
    let shared = Arc::clone(&room);
    let fake = Fake::handing(move |request| {
        let (status, body) = seen(&shared, |room| room.answer(&request));
        Box::pin(async move {
            Ok(Response {
                status,
                headers: Vec::new(),
                body,
            })
        })
    });
    (room, fake)
}

impl Room {
    fn answer(&mut self, request: &Request) -> (u16, String) {
        let path = request.url.trim_start_matches(BASE);
        let body: serde_json::Value =
            serde_json::from_str(request.body.as_deref().unwrap_or("null")).unwrap_or_default();
        if path.ends_with("/AuthenticateByName") {
            return self.signed_in(body["Pw"].as_str().unwrap_or_default());
        }
        let carried = header(request, "X-Emby-Token").unwrap_or_default();
        if !self.sessions.iter().any(|(token, _)| *token == carried) {
            return (401, String::new());
        }
        if path == "/Sessions" {
            let listed: Vec<_> = self
                .sessions
                .iter()
                .map(|(_, device)| serde_json::json!({ "UserId": ADMIN, "DeviceId": device }))
                .collect();
            return (200, serde_json::Value::from(listed).to_string());
        }
        if path.starts_with("/Devices") {
            self.sessions.retain(|(token, _)| *token != carried);
        } else if path.ends_with("/Policy") {
            self.locked_at = body["LockedOutDate"].as_i64().unwrap_or_default();
        } else if path.ends_with("/Password") {
            self.worded(&carried, body["NewPw"].as_str().unwrap_or_default());
        } else {
            let policy = serde_json::json!({ "LockedOutDate": self.locked_at });
            return (200, serde_json::json!({ "Policy": policy }).to_string());
        }
        (204, String::new())
    }

    fn signed_in(&mut self, password: &str) -> (u16, String) {
        let is_old = password == administrator().password && self.set > 0;
        let is_right = password == self.password || (is_old && self.takes_the_old > 0);
        if self.dazed && self.set > 0 {
            return (500, String::new());
        }
        if is_right && self.set > 0 && self.relocks > 0 {
            self.relocks -= 1;
            self.locked_at = 1_800_000_000_000;
        }
        if self.locked_at != 0 {
            return (403, "temporarily locked out".to_owned());
        }
        if !is_right || self.shuts && self.set > 0 {
            return (401, String::new());
        }
        if is_old {
            self.takes_the_old = self.takes_the_old.saturating_sub(1);
        }
        self.opened += 1;
        let token = format!("token{}", self.opened);
        let device = "lemonfiber-setup".to_owned();
        self.sessions.retain(|(_, at)| *at != device);
        self.sessions.push((token.clone(), device));
        (200, SIGNED_IN.replace("token", &token))
    }

    fn worded(&mut self, carried: &str, password: &str) {
        self.set += 1;
        let ends_all = self.ends_every_session;
        self.sessions
            .retain(|(token, _)| token == carried && !ends_all);
        if self.outlives > 0 {
            self.outlives -= 1;
            let tablet = ("of-tablet".to_owned(), "tablet".to_owned());
            self.sessions.push(tablet);
        }
        password.clone_into(&mut self.password);
    }
}

fn detail(outcome: Result<(), Failure>) -> String {
    match outcome {
        Err(Failure::Refused { detail, .. }) => detail,
        other => format!("not refused: {other:?}"),
    }
}

/// What replacing the password came to on an Emby like `room`, and that Emby after it.
async fn replaced(room: Room) -> (Result<(), Failure>, Room) {
    let (room, fake) = house(room);
    let came = reader(&fake)
        .replace_admin_password(&another_password())
        .await;
    (came, seen(&room, std::mem::take))
}

#[tokio::test(start_paused = true)]
async fn the_new_password_opens_alone_and_no_other_session_is_left() {
    for (outlives, set) in [(0, 2), (3, 5)] {
        let (came, room) = replaced(Room {
            outlives,
            ..Room::default()
        })
        .await;
        assert!(came.is_ok(), "{came:?}");
        assert_eq!((room.set, room.sessions.len()), (set, 0));
        assert_eq!(room.password, another_password());
    }
    let (came, room) = replaced(Room {
        outlives: 99,
        ..Room::default()
    })
    .await;
    assert!(detail(came).contains("may still be open"));
    assert_eq!(room.set, 10);
}

#[tokio::test(start_paused = true)]
async fn a_lock_is_taken_off_before_a_refusal_counts() {
    let (came, room) = replaced(Room {
        relocks: 2,
        ..Room::default()
    })
    .await;
    assert!(came.is_ok(), "{came:?}");
    assert_eq!(room.locked_at, 0);

    let (came, _) = replaced(Room {
        relocks: 99,
        ..Room::default()
    })
    .await;
    assert!(matches!(came, Err(Failure::Unavailable { .. })), "{came:?}");

    let (came, _) = replaced(Room {
        relocks: 1,
        ends_every_session: true,
        ..Room::default()
    })
    .await;
    assert!(matches!(came, Err(Failure::Unavailable { .. })), "{came:?}");
}

#[tokio::test(start_paused = true)]
async fn the_new_password_is_set_again_where_the_one_before_still_opens() {
    let (came, room) = replaced(Room {
        takes_the_old: 1,
        ..Room::default()
    })
    .await;
    assert!(came.is_ok(), "{came:?}");
    assert_eq!(room.set, 4);

    let (came, _) = replaced(Room {
        takes_the_old: 99,
        ..Room::default()
    })
    .await;
    assert!(detail(came).contains("not in force"));
}

#[tokio::test(start_paused = true)]
async fn a_new_password_that_opens_nothing_is_refused_and_not_unauthorised() {
    let (came, _) = replaced(Room {
        shuts: true,
        ..Room::default()
    })
    .await;
    assert!(detail(came).contains("did not take the new password"));
}

#[tokio::test(start_paused = true)]
async fn a_sign_in_that_proves_nothing_after_the_change_leaves_it_unknown() {
    let (came, room) = replaced(Room {
        dazed: true,
        ..Room::default()
    })
    .await;
    assert!(matches!(came, Err(Failure::Unavailable { .. })), "{came:?}");
    assert_eq!(room.password, another_password());
}

#[tokio::test(start_paused = true)]
async fn the_password_in_force_may_be_set_once_more() {
    let (_, fake) = house(Room::default());
    let same = administrator().password;
    assert!(reader(&fake).replace_admin_password(&same).await.is_ok());
}

#[tokio::test]
async fn a_password_in_force_emby_refuses_changes_nothing_and_no_answer_is_said() {
    let (room, fake) = house(Room::default());
    seen(&room, |room| room.password = another_password());
    let came = reader(&fake)
        .replace_admin_password(&another_password())
        .await;
    assert!(
        matches!(came, Err(Failure::Unauthorised { .. })),
        "{came:?}"
    );
    assert_eq!(seen(&room, |room| room.set), 0);

    let silent = Fake::in_turn(vec![
        Answer::reply(200, SIGNED_IN),
        Answer::reply(204, ""),
        Answer::Silent,
    ]);
    let came = reader(&silent)
        .replace_admin_password(&another_password())
        .await;
    assert!(matches!(came, Err(Failure::Unavailable { .. })), "{came:?}");
}
