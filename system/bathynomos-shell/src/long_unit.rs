//! Units of the system that write a whole disk, which takes minutes.

use async_io::Timer;
use bathynomos_system::bus::RECONNECT_AFTER;
use bathynomos_system::system_units;
use tracing::warn;
use zbus::Connection;

use crate::logind;

/// Starts `unit`, or waits for it if it runs already, and keeps the console awake until it
/// has ended. The bus may go away meanwhile.
pub async fn run(
    connect: impl AsyncFn() -> zbus::Result<Connection>,
    unit: &str,
) -> Result<(), system_units::Error> {
    let mut bus = connect().await?;
    let mut lost = false;
    loop {
        let _awake = logind::stay_awake(&bus).await;
        match system_units::run(&bus, unit).await {
            Err(system_units::Error::Lost) => {
                warn!("the bus went away: still writing");
                lost = true;
            }
            // systemd may come back to the bus after the shell does.
            Err(system_units::Error::Bus(error)) if lost => {
                warn!(%error, "systemd does not answer: still writing");
            }
            ended => return ended,
        }
        bus = loop {
            Timer::after(RECONNECT_AFTER).await;
            if let Ok(bus) = connect().await {
                break bus;
            }
        };
    }
}
