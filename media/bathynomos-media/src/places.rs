//! Which place a book goes on from, when it is listened to here and on other devices.

use bathynomos_audio_core::server::Stop;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// When the listener was last at the place that this device and the server both knew, as
/// each of them says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Met {
    pub here: Timestamp,
    pub there: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Both know it.
    Same,
    /// That of this device, which the server is to know.
    Here,
    /// That of the server.
    There,
}

/// The listener goes on from where they moved since the two met. If they did on both sides,
/// the one that is further wins: an old place that is played for a moment loses none that
/// was reached elsewhere.
pub fn next(here: Option<&Stop>, there: Option<&Stop>, met: Option<Met>) -> Next {
    let (here, there) = match (here, there) {
        (None, None) => return Next::Same,
        (Some(_), None) => return Next::Here,
        (None, Some(_)) => return Next::There,
        (Some(here), Some(there)) => (here, there),
    };
    let has_moved_here = met.is_none_or(|met| met.here != here.heard);
    let has_moved_there = met.is_none_or(|met| met.there != there.heard);
    match (has_moved_here, has_moved_there) {
        (false, false) => Next::Same,
        (true, false) => Next::Here,
        (false, true) => Next::There,
        (true, true) if (here.is_finished, here.at) > (there.is_finished, there.at) => Next::Here,
        (true, true) => Next::There,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn stop(at: u64, heard: i64) -> Stop {
        Stop {
            shelf: "tides".to_owned(),
            at: Duration::from_secs(at),
            length: Duration::ZERO,
            is_finished: false,
            heard: Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_secs(heard),
        }
    }

    #[test]
    fn the_place_that_moved_wins_and_then_the_furthest() {
        let met = |here: &Stop, there: &Stop| {
            Some(Met {
                here: here.heard,
                there: there.heard,
            })
        };
        // The clocks do not agree.
        let (here, there) = (stop(100, 50), stop(100, 90));
        let both = met(&here, &there);
        assert_eq!(next(Some(&here), Some(&there), both), Next::Same);
        // Even back to an earlier place.
        assert_eq!(next(Some(&stop(10, 60)), Some(&there), both), Next::Here);
        assert_eq!(next(Some(&here), Some(&stop(10, 95)), both), Next::There);
        let far = stop(900, 95);
        assert_eq!(next(Some(&stop(110, 99)), Some(&far), both), Next::There);
        assert_eq!(next(Some(&stop(950, 91)), Some(&far), both), Next::Here);
        assert_eq!(next(Some(&here), Some(&far), None), Next::There);
        assert_eq!(next(Some(&here), None, None), Next::Here);
        assert_eq!(next(None, Some(&there), None), Next::There);
    }
}
