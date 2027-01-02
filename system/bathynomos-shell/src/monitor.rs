//! Tells the journal how fast the machine runs and how hot it is while a game does, so that
//! the logs of a player ([ADR 0112](../../../docs/adr/0112-the-logs-by-a-phone.md)) explain a
//! game that runs badly.
//!
//! All of it comes from the files that the kernel has for every machine, under names that the
//! drivers give.

use std::convert::Infallible;
use std::fmt::{self, Display};
use std::fs;
use std::future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_io::Timer;
use tracing::info;

/// Where the kernel tells of the machine.
pub const SYS: &str = "/sys";

/// Between two measures.
const INTERVAL: Duration = Duration::from_secs(10);

pub struct Monitor {
    sys: PathBuf,
    /// Those of the machine, once the game that runs was measured.
    sensors: Option<Arc<Sensors>>,
    /// While a game runs.
    next: Option<Instant>,
}

impl Monitor {
    pub fn new(sys: &Path) -> Self {
        Self {
            sys: sys.to_owned(),
            sensors: None,
            next: None,
        }
    }

    /// Another game runs: what the machine can do is told again.
    pub fn forget(&mut self) {
        self.sensors = None;
    }

    /// Measures the machine again and again while a game `runs`. It may be left at any moment:
    /// a measure that is not told is taken again.
    pub async fn follow(&mut self, runs: bool) -> Infallible {
        if runs {
            loop {
                let next = *self.next.get_or_insert_with(Instant::now);
                Timer::at(next).await;
                self.measure().await;
            }
        } else {
            self.next = None;
            future::pending().await
        }
    }

    async fn measure(&mut self) {
        let sensors = match &self.sensors {
            Some(sensors) => Arc::clone(sensors),
            None => {
                let sys = self.sys.clone();
                let (sensors, ranges) = blocking::unblock(move || {
                    let sensors = Sensors::find(&sys);
                    let ranges = sensors.ranges();
                    (Arc::new(sensors), ranges)
                })
                .await;
                info!(
                    ranges = %Listed(&ranges),
                    cooling = %Listed(&sensors.cooling),
                    "what the machine has to run the game"
                );
                Arc::clone(self.sensors.insert(sensors))
            }
        };
        let (clocks, temperatures) =
            blocking::unblock(move || (sensors.clocks(), sensors.temperatures())).await;
        info!(
            clocks = %Listed(&clocks),
            temperatures = %Listed(&temperatures),
            "how the machine runs the game"
        );
        self.next = Some(Instant::now() + INTERVAL);
    }
}

/// Values one after the other, as a field of the journal.
struct Listed<'a>(&'a [String]);

impl Display for Listed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(" "))
    }
}

/// The files that tell of the machine.
#[derive(Debug, Default)]
struct Sensors {
    clocks: Vec<Clock>,
    temperatures: Vec<Temperature>,
    /// The kinds of what cools the machine, or slows it down to.
    cooling: Vec<String>,
}

#[derive(Debug)]
struct Temperature {
    name: String,
    file: PathBuf,
    /// What it is the temperature of.
    device: PathBuf,
}

/// What runs at a speed that changes.
#[derive(Debug)]
struct Clock {
    name: String,
    directory: PathBuf,
    /// What runs at it.
    device: PathBuf,
    files: Files,
}

/// The names of the files of a clock.
#[derive(Debug, Clone, Copy)]
struct Files {
    now: &'static str,
    /// The highest that heat, power and settings allow at this moment.
    limit: &'static str,
    lowest: &'static str,
    highest: &'static str,
    /// Of their unit in a megahertz.
    in_megahertz: u64,
}

const PROCESSOR: Files = Files {
    now: "scaling_cur_freq",
    limit: "scaling_max_freq",
    lowest: "cpuinfo_min_freq",
    highest: "cpuinfo_max_freq",
    in_megahertz: 1_000,
};

/// The GPU of a machine with a device tree, and its memory.
const DEVICE: Files = Files {
    now: "cur_freq",
    limit: "max_freq",
    lowest: "min_freq",
    highest: "max_freq",
    in_megahertz: 1_000_000,
};

/// An Intel GPU, with each of its two drivers.
const INTEL: Files = Files {
    now: "gt_act_freq_mhz",
    limit: "gt_max_freq_mhz",
    lowest: "gt_RPn_freq_mhz",
    highest: "gt_RP0_freq_mhz",
    in_megahertz: 1,
};
const INTEL_XE: Files = Files {
    now: "act_freq",
    limit: "max_freq",
    lowest: "rpn_freq",
    highest: "rp0_freq",
    in_megahertz: 1,
};

/// The GPU of an AMD machine, whose driver tells neither a limit nor a range here.
const MONITORED: Files = Files {
    now: "freq1_input",
    limit: "",
    lowest: "",
    highest: "",
    in_megahertz: 1_000_000,
};

impl Sensors {
    fn find(sys: &Path) -> Self {
        let monitors = entries(&sys.join("class/hwmon"));
        let monitors: Vec<_> = monitors
            .into_iter()
            .filter_map(|monitor| Some((text(&monitor.join("name"))?, monitor)))
            .collect();
        let zones: Vec<_> = entries(&sys.join("class/thermal"))
            .into_iter()
            .filter(|zone| zone.join("temp").exists())
            .filter_map(|zone| {
                Some(Temperature {
                    name: text(&zone.join("type"))?,
                    file: zone.join("temp"),
                    device: zone,
                })
            })
            .collect();
        // The kernel shows most zones as monitors too, under nearly the same name.
        let is_zone = |name: &str| zones.iter().any(|zone| zone.name.replace('-', "_") == name);
        let temperatures = monitors
            .iter()
            .filter(|(name, _)| !is_zone(name))
            .map(|(name, monitor)| Temperature {
                name: name.clone(),
                file: monitor.join("temp1_input"),
                device: monitor.join("device"),
            })
            .filter(|temperature| temperature.file.exists())
            .collect::<Vec<_>>();
        let temperatures = temperatures.into_iter().chain(zones).collect();

        let cards = entries(&sys.join("class/drm"));
        let directories = [
            (PROCESSOR, entries(&sys.join("devices/system/cpu/cpufreq"))),
            (DEVICE, entries(&sys.join("class/devfreq"))),
            (INTEL, cards.clone()),
        ];
        let named = directories.into_iter().flat_map(|(files, directories)| {
            let directories = directories.into_iter();
            directories.map(move |directory| {
                let device = directory.join("device");
                (name_of(&directory), directory, device, files)
            })
        });
        let xe = cards.iter().map(|card| {
            let device = card.join("device");
            (
                name_of(card),
                device.join("tile0/gt0/freq0"),
                device,
                INTEL_XE,
            )
        });
        let monitored = monitors.into_iter().map(|(name, monitor)| {
            let device = monitor.join("device");
            (name, monitor, device, MONITORED)
        });
        let clocks = named
            .chain(xe)
            .chain(monitored)
            .filter(|(_, directory, _, files)| directory.join(files.now).exists())
            .map(|(name, directory, device, files)| Clock {
                name,
                directory,
                device,
                files,
            })
            .collect();

        let mut cooling: Vec<_> = entries(&sys.join("class/thermal"))
            .iter()
            .filter(|device| device.join("cur_state").exists())
            .filter_map(|device| text(&device.join("type")))
            .collect();
        cooling.sort();
        cooling.dedup();
        Self {
            clocks,
            temperatures,
            cooling,
        }
    }

    /// From the lowest clock to the highest, in megahertz.
    fn ranges(&self) -> Vec<String> {
        let clocks = self.clocks.iter().filter(|clock| !sleeps(&clock.device));
        clocks
            .filter_map(|clock| {
                let lowest = clock.read(clock.files.lowest)?;
                let highest = clock.read(clock.files.highest)?;
                Some(format!("{}={lowest}-{highest}", clock.name))
            })
            .collect()
    }

    /// The clocks now, each with its limit, in megahertz.
    fn clocks(&self) -> Vec<String> {
        let clocks = self.clocks.iter().filter(|clock| !sleeps(&clock.device));
        clocks
            .filter_map(|clock| {
                let now = clock.read(clock.files.now)?;
                Some(match clock.read(clock.files.limit) {
                    Some(limit) => format!("{}={now}/{limit}", clock.name),
                    None => format!("{}={now}", clock.name),
                })
            })
            .collect()
    }

    /// In degrees Celsius. A sensor whose part is off has no answer.
    fn temperatures(&self) -> Vec<String> {
        let sensors = self.temperatures.iter();
        sensors
            .filter(|temperature| !sleeps(&temperature.device))
            .filter_map(|Temperature { name, file, .. }| {
                let millidegrees: i64 = text(file)?.parse().ok()?;
                Some(format!("{name}={}", millidegrees / 1_000))
            })
            .collect()
    }
}

impl Clock {
    /// In megahertz.
    fn read(&self, file: &str) -> Option<u64> {
        let value: u64 = text(&self.directory.join(file))?.parse().ok()?;
        Some(value / self.files.in_megahertz)
    }
}

/// Whether the kernel has turned `device` off since nothing uses it, as it does the second
/// graphics of a laptop. Reading the files of some drivers would wake it each time.
fn sleeps(device: &Path) -> bool {
    text(&device.join("power/runtime_status"))
        .is_some_and(|status| ["suspended", "suspending"].contains(&status.as_str()))
}

/// The paths in a directory, in the order of their names.
fn entries(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    let mut entries: Vec<_> = entries.map(|entry| entry.path()).collect();
    entries.sort();
    entries
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The text of a file, on one line and without spaces, which part the values of a field.
fn text(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.split_whitespace().collect::<Vec<_>>().join("-");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::pin::pin;

    use async_io::block_on;
    use futures_util::FutureExt as _;
    use futures_util::future::{Either, select};

    use super::*;

    fn machine(files: &[(&str, &str)]) -> io::Result<tempfile::TempDir> {
        let sys = tempfile::tempdir()?;
        for (path, content) in files {
            let path = sys.path().join(path);
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory)?;
            }
            fs::write(path, format!("{content}\n"))?;
        }
        Ok(sys)
    }

    #[test]
    fn a_board_tells_its_clocks_its_zones_and_what_cools_it() -> io::Result<()> {
        let sys = machine(&[
            (
                "devices/system/cpu/cpufreq/policy0/scaling_cur_freq",
                "1416000",
            ),
            (
                "devices/system/cpu/cpufreq/policy0/scaling_max_freq",
                "1608000",
            ),
            (
                "devices/system/cpu/cpufreq/policy0/cpuinfo_min_freq",
                "408000",
            ),
            (
                "devices/system/cpu/cpufreq/policy0/cpuinfo_max_freq",
                "1992000",
            ),
            ("devices/system/cpu/cpufreq/boost", "1"),
            ("class/devfreq/fde60000.gpu/cur_freq", "800000000"),
            ("class/devfreq/fde60000.gpu/min_freq", "200000000"),
            ("class/devfreq/fde60000.gpu/max_freq", "1000000000"),
            ("class/thermal/thermal_zone0/type", "cpu-thermal"),
            ("class/thermal/thermal_zone0/temp", "84567"),
            ("class/hwmon/hwmon0/name", "cpu_thermal"),
            ("class/hwmon/hwmon0/temp1_input", "84567"),
            ("class/thermal/cooling_device0/type", "cpufreq-cpu0"),
            ("class/thermal/cooling_device0/cur_state", "3"),
            ("class/thermal/cooling_device1/type", "pwm fan"),
            ("class/thermal/cooling_device1/cur_state", "0"),
        ])?;
        let sensors = Sensors::find(sys.path());
        assert_eq!(
            sensors.ranges(),
            ["policy0=408-1992", "fde60000.gpu=200-1000"]
        );
        assert_eq!(
            sensors.clocks(),
            ["policy0=1416/1608", "fde60000.gpu=800/1000"]
        );
        assert_eq!(sensors.temperatures(), ["cpu-thermal=84"]);
        assert_eq!(sensors.cooling, ["cpufreq-cpu0", "pwm-fan"]);
        Ok(())
    }

    #[test]
    fn a_pc_tells_the_clock_of_its_graphics_whoever_made_them() -> io::Result<()> {
        let sys = machine(&[
            ("class/hwmon/hwmon3/name", "amdgpu"),
            ("class/hwmon/hwmon3/freq1_input", "1600000000"),
            ("class/hwmon/hwmon3/temp1_input", "71000"),
            ("class/hwmon/hwmon4/name", "k10temp"),
            ("class/hwmon/hwmon4/temp1_input", "79125"),
            ("class/drm/card1/gt_act_freq_mhz", "1100"),
            ("class/drm/card1/gt_max_freq_mhz", "1300"),
            ("class/drm/card1/gt_RPn_freq_mhz", "100"),
            ("class/drm/card1/gt_RP0_freq_mhz", "1300"),
            ("class/drm/card2/device/tile0/gt0/freq0/act_freq", "2000"),
        ])?;
        let sensors = Sensors::find(sys.path());
        assert_eq!(
            sensors.clocks(),
            ["card1=1100/1300", "card2=2000", "amdgpu=1600"]
        );
        assert_eq!(sensors.ranges(), ["card1=100-1300"]);
        assert_eq!(sensors.temperatures(), ["amdgpu=71", "k10temp=79"]);
        Ok(())
    }

    #[test]
    fn what_the_kernel_turned_off_is_left_asleep() -> io::Result<()> {
        let sys = machine(&[
            ("class/drm/card1/device/tile0/gt0/freq0/act_freq", "2000"),
            ("class/drm/card1/device/tile0/gt0/freq0/rpn_freq", "300"),
            ("class/drm/card1/device/tile0/gt0/freq0/rp0_freq", "2400"),
            ("class/drm/card1/device/power/runtime_status", "suspended"),
            ("class/hwmon/hwmon1/name", "amdgpu"),
            ("class/hwmon/hwmon1/freq1_input", "1600000000"),
            ("class/hwmon/hwmon1/temp1_input", "71000"),
            ("class/hwmon/hwmon1/device/power/runtime_status", "active"),
            ("class/hwmon/hwmon2/name", "xe"),
            ("class/hwmon/hwmon2/temp1_input", "50000"),
            (
                "class/hwmon/hwmon2/device/power/runtime_status",
                "suspended",
            ),
        ])?;
        let sensors = Sensors::find(sys.path());
        assert_eq!(sensors.clocks(), ["amdgpu=1600"]);
        assert!(sensors.ranges().is_empty());
        assert_eq!(sensors.temperatures(), ["amdgpu=71"]);
        let status = "class/drm/card1/device/power/runtime_status";
        fs::write(sys.path().join(status), "active\n")?;
        assert_eq!(sensors.clocks(), ["card1=2000", "amdgpu=1600"]);
        assert_eq!(sensors.ranges(), ["card1=300-2400"]);
        Ok(())
    }

    #[test]
    fn the_machine_is_measured_while_a_game_runs_only() -> io::Result<()> {
        let sys = machine(&[])?;
        let mut monitor = Monitor::new(sys.path());
        assert!(monitor.follow(false).now_or_never().is_none());
        assert!(monitor.next.is_none() && monitor.sensors.is_none());
        block_on(async {
            let measures = pin!(monitor.follow(true));
            let ended = select(measures, Timer::after(Duration::from_secs(1))).await;
            assert!(matches!(ended, Either::Right(_)));
        });
        assert!(monitor.sensors.is_some());
        assert!(monitor.next.is_some_and(|next| next > Instant::now()));
        // Paused: the next measure is at once when the game goes on.
        assert!(monitor.follow(false).now_or_never().is_none());
        assert!(monitor.next.is_none());
        monitor.forget();
        assert!(monitor.sensors.is_none());
        Ok(())
    }
}
