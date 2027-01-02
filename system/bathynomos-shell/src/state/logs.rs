//! The stage "Problem report" of Settings, which offers the logs of the console to a phone
//! (`docs/design/content.md`, "Problem report"). Nothing listens on the network but while it
//! shows a code or prepares one.

use bathynomos_library::ProfileName;

use super::network::Connections;
use super::settings::Place;
use super::{Act, Effect, SPINNER_MINIMUM_MS, Shell, Sleep};
use crate::logs::{News, OfferId, Report};

/// How far the stage is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum LogsStep {
    /// It waits for a network that a phone can reach the console by, and goes on by itself
    /// once there is one.
    #[default]
    NoNetwork,
    Preparing,
    /// The address that the code holds.
    Code(String),
    /// The phone cannot reach the address any more.
    Ended,
    Failed,
}

impl LogsStep {
    /// Whether it has its one button, which asks for a new code.
    pub fn has_button(&self) -> bool {
        matches!(self, Self::Ended | Self::Failed)
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Logs {
    /// While the stage is open.
    stage: Option<Stage>,
    /// Tells the reports of one offer from those of the one before.
    last: OfferId,
}

#[derive(Debug, Clone)]
struct Stage {
    step: LogsStep,
    /// By which the phone would reach the console, if any.
    connections: Option<Connections>,
    since_ms: u64,
    /// Held while the spinner has not shown long enough.
    news: Option<News>,
}

impl Stage {
    /// Whether the program runs.
    fn is_offering(&self) -> bool {
        matches!(self.step, LogsStep::Preparing | LogsStep::Code(_))
    }

    /// Nothing starts again by itself: the player may have left the console.
    fn stop(&mut self) {
        self.step = match self.step {
            LogsStep::Code(_) => LogsStep::Ended,
            _ => LogsStep::Failed,
        };
        self.news = None;
    }

    fn spinner_end_ms(&self) -> u64 {
        self.since_ms + SPINNER_MINIMUM_MS
    }
}

impl Shell {
    /// What the stage shows while it is open.
    pub fn logs_step(&self) -> Option<&LogsStep> {
        Some(&self.logs.stage.as_ref()?.step)
    }

    pub(super) fn act_logs(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        match action {
            Act::Back => {
                self.settings_screen.place = Place::Rows;
                self.stop_repeat();
                Vec::new()
            }
            Act::Move(direction) => self.boundary(Some(direction), repeat),
            Act::Accept if self.logs_step().is_some_and(LogsStep::has_button) => {
                self.stop_repeat();
                self.offer_logs().into_iter().collect()
            }
            Act::Accept => Vec::new(),
        }
    }

    /// Begins anew, with a code of its own once there is a network.
    fn offer_logs(&mut self) -> Option<Effect> {
        let connections = self.networks.connections();
        let connections = connections.filter(Connections::any);
        let offers = connections.is_some();
        self.logs.stage = Some(Stage {
            step: if offers {
                LogsStep::Preparing
            } else {
                LogsStep::NoNetwork
            },
            connections,
            since_ms: self.now_ms,
            news: None,
        });
        offers.then(|| {
            self.logs.last = self.logs.last.next();
            Effect::OfferLogs(self.logs.last)
        })
    }

    pub(super) fn logs_reported(&mut self, report: Report) {
        let offer = self.logs.last;
        let stage = self.logs.stage.as_mut();
        if let Some(stage) = stage.filter(|stage| stage.is_offering() && report.offer == offer) {
            stage.news = Some(report.news);
        }
    }

    pub(super) fn logs_deadline_ms(&self) -> Option<u64> {
        let stage = self.logs.stage.as_ref()?;
        stage.news.as_ref()?;
        (stage.step == LogsStep::Preparing).then(|| stage.spinner_end_ms())
    }

    /// Offers the logs for as long as the stage is open, the console is awake and its
    /// network stays the same.
    pub(super) fn follow_logs(&mut self) -> Option<Effect> {
        if self.settings_screen.place() != Place::Logs || !self.settings_open() {
            let left = self.logs.stage.take();
            return left
                .filter(Stage::is_offering)
                .map(|_| Effect::WithdrawLogs);
        }
        let connections = self.networks.connections();
        let is_asleep = self.sleep == Sleep::Asleep;
        let begins = match &self.logs.stage {
            None => true,
            Some(stage) => {
                stage.step == LogsStep::NoNetwork
                    && connections.as_ref().is_some_and(Connections::any)
                    && connections != stage.connections
                    && !is_asleep
            }
        };
        if begins {
            return self.offer_logs();
        }
        if !connections.as_ref().is_some_and(Connections::any)
            && let Some(stage) = &mut self.logs.stage
            && stage.step == LogsStep::NoNetwork
        {
            // The same network may give an address when it comes back.
            stage.connections = None;
        }
        let now_ms = self.now_ms;
        let stage = self
            .logs
            .stage
            .as_mut()
            .filter(|stage| stage.is_offering())?;
        if is_asleep || stage.connections != connections {
            stage.stop();
            return Some(Effect::WithdrawLogs);
        }
        if stage.step != LogsStep::Preparing || now_ms >= stage.spinner_end_ms() {
            match stage.news.take() {
                Some(News::Ready(address)) => stage.step = LogsStep::Code(address),
                Some(News::NoNetwork) => stage.step = LogsStep::NoNetwork,
                Some(News::Ended) => stage.stop(),
                None => {}
            }
        }
        None
    }

    /// The names that people gave, which the logs must not tell.
    pub fn given_names(&self) -> Vec<String> {
        let home = self.home_devices();
        let players = self.profiles.listed().map(|profile| &profile.name);
        let players = players.chain(home.players.iter().map(|unknown| &unknown.player.name));
        let players = players.filter_map(|name| match name {
            ProfileName::Chosen(name) => Some(name.clone()),
            ProfileName::Default(_) => None,
        });
        let devices = home.devices.iter().chain(&home.undecided);
        let devices = devices.map(|device| &device.name);
        let friends = home.friends.iter().map(|friend| &friend.name);
        let paired = self
            .no_controller
            .paired()
            .iter()
            .map(|device| &device.name);
        let devices = devices.chain(friends).chain(paired).chain([&home.name]);
        let devices = devices.cloned();
        let library = self.library();
        let games = (0..library.len()).filter_map(|index| library.get(index));
        let games = games.map(|game| game.title.clone());
        // Such as "2048", which is also a clock: it would take the measures out.
        let games = games.filter(|title| !title.bytes().all(|byte| byte.is_ascii_digit()));
        let wifi = self.networks.wifi();
        let networks = wifi.iter().flat_map(|wifi| &wifi.networks);
        let networks = networks
            .filter(|network| network.known)
            .map(|network| network.id.ssid.to_string());
        players
            .chain(devices)
            .chain(networks)
            .chain(games)
            .collect()
    }
}
