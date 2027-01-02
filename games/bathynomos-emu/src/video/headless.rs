//! A context for the tests that read back what the GPU drew.
#![allow(unsafe_code)]

use std::rc::Rc;

use anyhow::Context as _;
use bathynomos_engine_io::egl::functions;
use glow::HasContext as _;
use khronos_egl as egl;

use super::hardware::{Copier, create_texture};
use super::layout::Rect;
use crate::libretro::HardwareFrame;

/// `EGL_PLATFORM_SURFACELESS_MESA`.
const PLATFORM_SURFACELESS: egl::Enum = 0x31DD;

/// An OpenGL ES 3 context, current on this thread, that draws off screen.
pub struct Headless {
    egl: egl::Instance<egl::Static>,
    display: egl::Display,
    context: egl::Context,
    surface: egl::Surface,
    pub gl: Rc<glow::Context>,
}

impl Headless {
    pub fn new() -> anyhow::Result<Headless> {
        let egl = egl::Instance::new(egl::Static);
        // SAFETY: the surfaceless platform takes no native display.
        let display = unsafe {
            egl.get_platform_display(
                PLATFORM_SURFACELESS,
                egl::DEFAULT_DISPLAY,
                &[egl::ATTRIB_NONE],
            )
        }?;
        egl.initialize(display)?;
        egl.bind_api(egl::OPENGL_ES_API)?;
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    egl::PBUFFER_BIT,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_ES3_BIT,
                    egl::NONE,
                ],
            )?
            .context("no configuration renders OpenGL ES 3 off screen")?;
        let context = egl.create_context(
            display,
            config,
            None,
            &[egl::CONTEXT_MAJOR_VERSION, 3, egl::NONE],
        )?;
        let surface = egl.create_pbuffer_surface(
            display,
            config,
            &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE],
        )?;
        egl.make_current(display, Some(surface), Some(surface), Some(context))?;
        // SAFETY: the context is current on this thread for the life of the
        // value.
        let gl = Rc::new(unsafe { functions(&egl) });
        Ok(Headless {
            egl,
            display,
            context,
            surface,
            gl,
        })
    }

    /// The pixels of `region` of `frame` as the host copies them, row by row from the top.
    pub fn read(&self, frame: &HardwareFrame, region: Rect) -> anyhow::Result<Vec<[u8; 4]>> {
        let gl = &self.gl;
        let (width, height) = (region.width, region.height);
        let mut bytes = vec![0; width as usize * height as usize * 4];
        // SAFETY: the context is current, the objects are its own, and `bytes` holds the
        // region.
        unsafe {
            let texture = create_texture(gl, glow::RGBA8, (width, height), glow::NEAREST)?;
            Copier::new(gl)?.copy(frame, region, texture)?;
            let framebuffer = gl.create_framebuffer().map_err(anyhow::Error::msg)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            gl.read_pixels(
                0,
                0,
                i32::try_from(width)?,
                i32::try_from(height)?,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut bytes)),
            );
            gl.delete_framebuffer(framebuffer);
            gl.delete_texture(texture);
        }
        let (pixels, _) = bytes.as_chunks::<4>();
        Ok(pixels.to_vec())
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_surface(self.display, self.surface);
        let _ = self.egl.destroy_context(self.display, self.context);
        // The display is not terminated: EGL gives every test of the process
        // the same one and does not count its users, so the tests still
        // running would lose it.
    }
}
