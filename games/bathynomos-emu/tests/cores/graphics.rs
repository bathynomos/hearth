//! The rendering context of a core that draws with the GPU, without a window,
//! and what it drew.

use crate::games::Rgb;
use crate::libretro::{Core, HardwareFrame};
use crate::machine::Player;
use crate::video::hardware::create_context;
use crate::video::headless::Headless;
use crate::video::layout::Rect;

/// The host's context, current on this thread.
pub struct Graphics {
    context: Headless,
}

impl Graphics {
    /// Gives `core` the context it asked for, if it asked for one. The core must
    /// be dropped first.
    pub fn start(core: &mut Core, player: &mut Player) -> anyhow::Result<Option<Graphics>> {
        let Some(renderer) = core.renderer() else {
            return Ok(None);
        };
        let context = Headless::new()?;
        let (geometry, _) = core.av_info();
        let core_context = create_context(renderer, (geometry.max_width, geometry.max_height))?;
        core.start_hardware(core_context, player)?;
        Ok(Some(Graphics { context }))
    }

    /// The pixels of `frame`, row by row from the top, as the host copies them.
    pub fn read(&self, frame: &HardwareFrame) -> anyhow::Result<Vec<Rgb>> {
        let (width, height) = frame.size;
        let whole = Rect {
            x: 0,
            y: 0,
            width,
            height,
        };
        let pixels = self.context.read(frame, whole)?;
        Ok(pixels.iter().map(|&[r, g, b, _]| [r, g, b]).collect())
    }
}
