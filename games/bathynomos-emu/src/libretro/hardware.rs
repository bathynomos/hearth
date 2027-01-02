//! Cores that draw with the GPU.
//!
//! A core asks for a rendering context with `SET_HW_RENDER` while it loads its game. The
//! host answers whether it can provide one, then creates it, once it has a window, as a
//! [`HardwareContext`]. With OpenGL ES, that is a context of the version the core asked for,
//! separate from the host's own, so that neither sees the other's state: the core draws into
//! the framebuffer of that context, which is current only while the core runs. With Vulkan,
//! the core draws into images of its own, on a device that it shares with the host, and hands
//! them over.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_uint, c_void};
use std::num::NonZeroU32;
use std::time::Duration;

use super::ffi;
use super::vulkan::Negotiation;

/// What a core draws with.
#[derive(Clone, Copy, Debug)]
pub enum Renderer {
    /// OpenGL ES of this major and minor version.
    OpenGlEs((u32, u32)),
    /// Vulkan, on the device that the core creates if it said how.
    Vulkan(Option<Negotiation>),
}

/// The API a core asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GraphicsApi {
    /// Major and minor version of OpenGL ES.
    OpenGlEs((u32, u32)),
    Vulkan,
}

/// The context a core asked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct HardwareRequest {
    pub(super) api: GraphicsApi,
    pub(super) bottom_left_origin: bool,
    /// Tells the core that its context is new and current.
    pub(super) reset: unsafe extern "C" fn(),
    /// Tells the core that its context is about to go.
    pub(super) destroy: Option<unsafe extern "C" fn()>,
}

impl HardwareRequest {
    /// The request of a `SET_HW_RENDER`, or `None` for a context the host does not provide:
    /// it draws with OpenGL ES 3 itself, which shares textures with Vulkan and no other API.
    pub(super) fn from_raw(callback: &ffi::HwRenderCallback) -> Option<HardwareRequest> {
        let version = (callback.version_major, callback.version_minor);
        let api = match callback.context_type {
            // This type says OpenGL ES 3.0 without the version.
            ffi::HW_CONTEXT_OPENGLES3 if version == (0, 0) => GraphicsApi::OpenGlEs((3, 0)),
            ffi::HW_CONTEXT_OPENGLES3 | ffi::HW_CONTEXT_OPENGLES_VERSION if version.0 == 3 => {
                GraphicsApi::OpenGlEs(version)
            }
            ffi::HW_CONTEXT_VULKAN => GraphicsApi::Vulkan,
            _ => return None,
        };
        // The rest of the request speaks of the framebuffer, which only OpenGL ES has.
        let has_framebuffer = api != GraphicsApi::Vulkan;
        if has_framebuffer && (callback.depth || callback.stencil) {
            return None;
        }
        Some(HardwareRequest {
            api,
            bottom_left_origin: has_framebuffer && callback.bottom_left_origin,
            reset: callback.context_reset?,
            destroy: callback.context_destroy,
        })
    }
}

/// The rendering context of a core, and the texture its frames come in.
pub trait HardwareContext {
    /// Starts a call into the core: its context, if it is one of OpenGL ES, becomes current
    /// on this thread in place of the host's. What the core draws waits on the GPU for the
    /// host's reads of the previous frame. After an error the host's is still current.
    fn enter(&mut self) -> anyhow::Result<()>;
    /// Makes the host's context current again. What the host draws waits on the GPU for
    /// the frame. After an error it is current too, unless EGL refuses it.
    fn leave(&mut self) -> anyhow::Result<()>;
    /// The name in the core's context of the framebuffer it draws into, if it has one.
    fn framebuffer(&self) -> Option<NonZeroU32>;
    /// What the core draws through, null when that is its current context.
    fn render_interface(&self) -> *const c_void;
    /// The core presents a picture of `size` pixels, which is within that of the texture, or
    /// repeats the last one with `None`. Returns whether there is a new one.
    fn present(&mut self, size: Option<(u32, u32)>) -> anyhow::Result<bool>;
    /// The texture of the host's context that the frame comes in.
    fn texture(&self) -> NonZeroU32;
    /// Width and height of the texture in pixels.
    fn size(&self) -> (u32, u32);
    /// How long the GPU took to draw a frame, for each frame it was timed for, in order.
    fn drawing_time(&mut self) -> Option<Duration>;
    /// The address of a function of the context, null when it has none of this name.
    fn proc_address(&self, name: &CStr) -> *const c_void;
}

/// A frame a core drew with the GPU, for the host to copy before the core runs again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwareFrame {
    pub texture: NonZeroU32,
    /// Width and height of the picture, at the texture's origin.
    pub size: (u32, u32),
    /// The first row of the texture is the bottom of the picture, as OpenGL draws, not
    /// the top.
    pub bottom_left_origin: bool,
}

/// The context of a running core and what it drew in the call in progress.
pub(super) struct Hardware {
    context: Box<dyn HardwareContext>,
    /// Size of the picture drawn since [`HardwareContext::enter`].
    drawn: anyhow::Result<Option<(c_uint, c_uint)>>,
}

impl Hardware {
    pub fn new(context: Box<dyn HardwareContext>) -> Hardware {
        Hardware {
            context,
            drawn: Ok(None),
        }
    }

    pub fn context(&mut self) -> &mut dyn HardwareContext {
        &mut *self.context
    }

    /// The core presents a picture of `size` pixels, or repeats the last one with `None`.
    pub fn present(&mut self, size: Option<(c_uint, c_uint)>) {
        if self.drawn.is_err() {
            return;
        }
        let most = self.context.size();
        let fits = size.is_none_or(|(width, height)| {
            (1..=most.0).contains(&width) && (1..=most.1).contains(&height)
        });
        let presented = if fits {
            self.context.present(size)
        } else {
            Err(anyhow::anyhow!(
                "the core drew a picture of {size:?} pixels where {most:?} fit"
            ))
        };
        match presented {
            Ok(true) => self.drawn = Ok(size),
            Ok(false) => {}
            Err(error) => self.drawn = Err(error),
        }
    }

    /// Takes the frame drawn since the core's context was entered, whose first row is
    /// the bottom one with `bottom_left_origin`.
    pub fn frame(&mut self, bottom_left_origin: bool) -> anyhow::Result<Option<HardwareFrame>> {
        let drawn = std::mem::replace(&mut self.drawn, Ok(None))?;
        Ok(drawn.map(|size| HardwareFrame {
            texture: self.context.texture(),
            size,
            bottom_left_origin,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn notified() {}

    fn callback(context_type: c_uint, version: (u32, u32)) -> ffi::HwRenderCallback {
        ffi::HwRenderCallback {
            context_type,
            context_reset: Some(notified),
            get_current_framebuffer: None,
            get_proc_address: None,
            depth: false,
            stencil: false,
            bottom_left_origin: true,
            version_major: version.0,
            version_minor: version.1,
            cache_context: false,
            context_destroy: Some(notified),
            debug_context: false,
        }
    }

    #[test]
    fn opengl_es_3_is_provided_in_the_version_asked_for() {
        for kind in [ffi::HW_CONTEXT_OPENGLES3, ffi::HW_CONTEXT_OPENGLES_VERSION] {
            let request = HardwareRequest::from_raw(&callback(kind, (3, 2)));
            assert_eq!(
                request.map(|request| request.api),
                Some(GraphicsApi::OpenGlEs((3, 2)))
            );
        }
        let unversioned = HardwareRequest::from_raw(&callback(ffi::HW_CONTEXT_OPENGLES3, (0, 0)));
        assert_eq!(
            unversioned.map(|request| request.api),
            Some(GraphicsApi::OpenGlEs((3, 0)))
        );
    }

    #[test]
    fn vulkan_is_provided_whatever_is_said_of_a_framebuffer() {
        let request = HardwareRequest::from_raw(&ffi::HwRenderCallback {
            depth: true,
            ..callback(ffi::HW_CONTEXT_VULKAN, (1 << 22 | 1 << 12, 0))
        });
        let asked = request.map(|request| (request.api, request.bottom_left_origin));
        assert_eq!(asked, Some((GraphicsApi::Vulkan, false)));
    }

    #[test]
    fn other_contexts_are_refused() {
        // OpenGL, OpenGL ES 2, OpenGL core, OpenGL ES of no version, Direct3D.
        for (kind, version) in [
            (1, (2, 1)),
            (2, (2, 0)),
            (3, (4, 3)),
            (5, (0, 0)),
            (7, (11, 0)),
        ] {
            assert!(HardwareRequest::from_raw(&callback(kind, version)).is_none());
        }
        let depth = ffi::HwRenderCallback {
            depth: true,
            ..callback(ffi::HW_CONTEXT_OPENGLES3, (3, 2))
        };
        assert!(HardwareRequest::from_raw(&depth).is_none());
        let silent = ffi::HwRenderCallback {
            context_reset: None,
            ..callback(ffi::HW_CONTEXT_OPENGLES3, (3, 2))
        };
        assert!(HardwareRequest::from_raw(&silent).is_none());
    }

    struct Target;

    impl HardwareContext for Target {
        fn enter(&mut self) -> anyhow::Result<()> {
            Ok(())
        }
        fn leave(&mut self) -> anyhow::Result<()> {
            Ok(())
        }
        fn framebuffer(&self) -> Option<NonZeroU32> {
            None
        }
        fn render_interface(&self) -> *const c_void {
            std::ptr::null()
        }
        fn present(&mut self, size: Option<(u32, u32)>) -> anyhow::Result<bool> {
            Ok(size.is_some())
        }
        fn texture(&self) -> NonZeroU32 {
            NonZeroU32::MIN
        }
        fn size(&self) -> (u32, u32) {
            (400, 480)
        }
        fn drawing_time(&mut self) -> Option<Duration> {
            None
        }
        fn proc_address(&self, _name: &CStr) -> *const c_void {
            std::ptr::null()
        }
    }

    #[test]
    fn a_frame_is_taken_once_and_fits_the_texture() -> anyhow::Result<()> {
        let mut hardware = Hardware::new(Box::new(Target));
        hardware.present(Some((400, 480)));
        let frame = hardware.frame(true)?;
        assert_eq!(frame.map(|frame| frame.size), Some((400, 480)));
        assert_eq!(hardware.frame(true)?, None);
        hardware.present(None);
        assert_eq!(hardware.frame(true)?, None);
        for size in [(401, 480), (400, 481), (0, 480), (400, 0)] {
            hardware.present(Some(size));
            hardware.present(Some((400, 480)));
            assert!(hardware.frame(true).is_err(), "{size:?}");
        }
        Ok(())
    }
}
