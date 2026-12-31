//! What Emby says that it did, looked at again before it is told as done.

use std::time::Duration;

/// How often something is asked for before it is said not to be done.
pub(super) const TRIES: usize = 5;

/// How long is waited before it is asked for again.
const BETWEEN: Duration = Duration::from_millis(200);

pub(super) const NOT_SEEN: &str =
    "Emby says that it did what was asked and does not show it, so ask again";

/// Wait before the try after `tried` others.
pub(super) async fn pause(tried: usize) {
    if tried > 0 {
        tokio::time::sleep(BETWEEN).await;
    }
}
