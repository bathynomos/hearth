//! How a game went from its start to its end, for the journal: the pictures that the player
//! saw, and how long the core and the GPU took for them.

use std::fmt;
use std::time::{Duration, Instant};

use crate::levels::is_timed;

/// A picture that stays this long is a stop that every player sees.
const STOP: Duration = Duration::from_millis(100);

/// Follows a game without keeping its frames: what it holds does not grow.
#[derive(Debug, Default)]
pub struct Session {
    /// When the latest picture was due, unless the game was paused since.
    latest: Option<Instant>,
    shown: Times,
    /// How many pictures the game had to show in that time.
    due: f64,
    stops: u64,
    emulated: Times,
    /// The frames that the GPU told of, and the time of those for which it counted some.
    told: u64,
    drawn: Times,
}

impl Session {
    /// A new picture is due at `now`, in a game that shows `rate` of them a second.
    pub fn picture(&mut self, now: Instant, rate: f64) {
        if let Some(latest) = self.latest.replace(now) {
            let shown = now - latest;
            self.shown.add(shown);
            self.due += shown.as_secs_f64() * rate;
            self.stops += u64::from(shown >= STOP);
        }
    }

    /// The pictures that were replaced before they were shown.
    fn missed(&self) -> u64 {
        (self.due.round() as u64).saturating_sub(self.shown.count)
    }

    /// The core returned after `time` from a frame, what it waited for the GPU included.
    pub fn emulated(&mut self, time: Duration) {
        self.emulated.add(time);
    }

    /// The GPU took `time` for a frame.
    pub fn drew(&mut self, time: Duration) {
        self.told += 1;
        if !time.is_zero() {
            self.drawn.add(time);
        }
    }

    /// The game is paused: the picture that stays replaces none.
    pub fn paused(&mut self) {
        self.latest = None;
    }

    /// Tells how the game went, if it was played at all.
    pub fn log(&self, options: &str) {
        let frames = self.emulated.count;
        if frames == 0 {
            return;
        }
        let drawn = is_timed(self.told, self.drawn.count, frames).then_some(&self.drawn);
        tracing::info!(
            pictures = self.shown.count,
            missed = self.missed(),
            stops = self.stops,
            shown_ms = %self.shown,
            emulated_ms = %self.emulated,
            drawn_ms = drawn.map(tracing::field::display),
            options,
            "game played"
        );
    }
}

/// The width of a step of [`Times`], and how many there are.
const STEP: Duration = Duration::from_micros(250);
const STEPS: usize = 4000;

/// Times, counted by steps.
#[derive(Debug)]
struct Times {
    /// The last one also counts all that is longer.
    steps: Box<[u32]>,
    count: u64,
    longest: Duration,
}

impl Default for Times {
    fn default() -> Times {
        Times {
            steps: vec![0; STEPS].into(),
            count: 0,
            longest: Duration::ZERO,
        }
    }
}

impl Times {
    fn add(&mut self, time: Duration) {
        let step = (time.as_micros() / STEP.as_micros()).min(STEPS as u128 - 1) as usize;
        self.steps[step] += 1;
        self.count += 1;
        self.longest = self.longest.max(time);
    }

    /// The time that this part of them do not exceed, to a step.
    fn at(&self, part: f64) -> Duration {
        let wanted = (self.count as f64 * part).ceil() as u64;
        let mut seen = 0;
        for (step, &count) in (1..STEPS as u32).zip(&self.steps) {
            seen += u64::from(count);
            if seen >= wanted {
                return (STEP * step).min(self.longest);
            }
        }
        self.longest
    }
}

/// The median, the 75th and 99th percentiles, and the longest. A game that draws every other
/// frame shows what it draws in the second.
impl fmt::Display for Times {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [median, usual, slow, longest] =
            [self.at(0.5), self.at(0.75), self.at(0.99), self.longest]
                .map(|time| time.as_secs_f64() * 1e3);
        write!(f, "{median:.1}/{usual:.1}/{slow:.1}/{longest:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    #[test]
    fn a_time_is_told_by_its_median_its_slow_ones_and_its_longest() {
        let mut times = Times::default();
        for _ in 0..97 {
            times.add(Duration::from_micros(4_050));
        }
        times.add(ms(30));
        times.add(ms(30));
        times.add(ms(2_000));
        assert_eq!(times.to_string(), "4.2/4.2/30.2/2000.0");
    }

    /// Shows pictures on a 60 Hz display, each for as many refreshes as `holds` says in turn.
    fn show(rate: f64, holds: &[u32]) -> Session {
        let mut session = Session::default();
        let mut now = Instant::now();
        session.picture(now, rate);
        for &hold in holds.iter().cycle().take(600) {
            now += Duration::from_secs(1).mul_f64(f64::from(hold) / 60.0);
            session.picture(now, rate);
        }
        session
    }

    #[test]
    fn the_pictures_missed_are_those_that_others_replaced() {
        // In time, on a display that the game does not follow.
        assert_eq!(show(50.0, &[1, 1, 1, 1, 2]).missed(), 0);
        assert_eq!(show(30.0, &[2]).missed(), 0);
        // One in two, then two in three.
        assert_eq!(show(60.0, &[2]).missed(), 600);
        assert_eq!(show(60.0, &[3]).missed(), 1200);
    }

    #[test]
    fn a_picture_that_stays_long_is_a_stop() {
        let session = show(60.0, &[1, 1, 1, 1, 1, 6]);
        assert_eq!((session.stops, session.missed()), (100, 500));
    }

    #[test]
    fn a_pause_misses_no_picture() {
        let start = Instant::now();
        let mut session = Session::default();
        session.picture(start, 60.0);
        session.paused();
        session.picture(start + ms(60_000), 60.0);
        session.picture(start + ms(60_016), 60.0);
        assert_eq!((session.shown.count, session.missed()), (1, 0));
    }

    #[test]
    fn a_frame_for_which_the_gpu_counted_nothing_has_no_time() {
        let mut session = Session::default();
        session.drew(Duration::ZERO);
        session.drew(ms(5));
        assert_eq!((session.told, session.drawn.count), (2, 1));
    }
}
