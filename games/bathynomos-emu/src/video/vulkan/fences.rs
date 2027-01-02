//! Fences that order the work of Vulkan and of the host's context on the GPU, as the sync
//! files of the kernel: `VK_KHR_external_semaphore_fd` on one side,
//! `EGL_ANDROID_native_fence_sync` on the other.

use std::os::fd::{AsRawFd as _, FromRawFd as _, IntoRawFd as _, OwnedFd};

use anyhow::Context as _;
use ash::{khr, vk};
use glow::HasContext as _;
use khronos_egl as egl;

use super::device::Device;

type Instance = egl::Instance<egl::Static>;

const EXTENSION: &str = "EGL_ANDROID_native_fence_sync";
const SYNC_NATIVE_FENCE: egl::Enum = 0x3144;
const SYNC_NATIVE_FENCE_FD: egl::Attrib = 0x3145;

pub const HANDLE: vk::ExternalSemaphoreHandleTypeFlags =
    vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD;

/// `eglDupNativeFenceFDANDROID`.
type DuplicateFn = unsafe extern "system" fn(egl::EGLDisplay, egl::EGLSync) -> i32;

/// Whether the host's context has such fences.
pub fn are_supported(egl: &Instance, display: egl::Display) -> anyhow::Result<bool> {
    let extensions = egl
        .query_string(Some(display), egl::EXTENSIONS)
        .context("cannot read the EGL extensions")?;
    Ok(extensions
        .to_string_lossy()
        .split(' ')
        .any(|extension| extension == EXTENSION))
}

/// The functions of both sides. The host's context is current whenever one is called.
pub struct Fences {
    egl: Instance,
    display: egl::Display,
    duplicate: DuplicateFn,
    semaphores: khr::external_semaphore_fd::Device,
}

impl Fences {
    pub fn new(egl: Instance, display: egl::Display, device: &Device) -> anyhow::Result<Fences> {
        let duplicate = egl
            .get_proc_address("eglDupNativeFenceFDANDROID")
            .context("no eglDupNativeFenceFDANDROID")?;
        Ok(Fences {
            // SAFETY: the specification of the extension, which the display has, gives the
            // function this signature.
            duplicate: unsafe {
                std::mem::transmute::<extern "system" fn(), DuplicateFn>(duplicate)
            },
            semaphores: khr::external_semaphore_fd::Device::new(&device.instance.raw, &device.raw),
            egl,
            display,
        })
    }

    /// Takes the fence of the work that signals `semaphore`, which was given to the GPU.
    /// `None` when that has ended. The semaphore can be used again.
    pub fn export(&self, semaphore: vk::Semaphore) -> anyhow::Result<Option<OwnedFd>> {
        let info = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(semaphore)
            .handle_type(HANDLE);
        // SAFETY: the semaphore was created for this, and its signal was submitted. The file
        // is the caller's, and -1 stands for a fence that the GPU has passed.
        unsafe {
            let file = self.semaphores.get_semaphore_fd(&info)?;
            Ok((file >= 0).then(|| OwnedFd::from_raw_fd(file)))
        }
    }

    /// Has the next work that waits for `semaphore`, which no work under way uses, wait for
    /// `fence`.
    pub fn import(&self, fence: OwnedFd, semaphore: vk::Semaphore) -> anyhow::Result<()> {
        let info = vk::ImportSemaphoreFdInfoKHR::default()
            .semaphore(semaphore)
            .flags(vk::SemaphoreImportFlags::TEMPORARY)
            .handle_type(HANDLE)
            .fd(fence.as_raw_fd());
        // SAFETY: the file is a fence, which Vulkan owns once it has accepted it.
        unsafe { self.semaphores.import_semaphore_fd(&info) }
            .context("Vulkan refused the fence of OpenGL ES")?;
        let _ = fence.into_raw_fd();
        Ok(())
    }

    /// Has the next commands of the host's context wait for `fence`.
    pub fn hold_back_the_host(&self, fence: OwnedFd) -> anyhow::Result<()> {
        let file = fence.as_raw_fd() as egl::Attrib;
        // SAFETY: the display is that of the current context. The file is a fence, which EGL
        // owns once it has accepted it. A sync object deleted while a wait for it is pending
        // lives until the wait ends.
        unsafe {
            let sync = self
                .egl
                .create_sync(
                    self.display,
                    SYNC_NATIVE_FENCE,
                    &[SYNC_NATIVE_FENCE_FD, file, egl::ATTRIB_NONE],
                )
                .context("OpenGL ES refused the fence of Vulkan")?;
            let _ = fence.into_raw_fd();
            let waited = self.egl.wait_sync(self.display, sync, 0);
            self.egl.destroy_sync(self.display, sync)?;
            waited.context("OpenGL ES cannot wait for Vulkan")
        }
    }

    /// The fence of all that the host's context `gl` was given so far, and now submits.
    /// `None` when that has ended.
    pub fn of_the_host(&self, gl: &glow::Context) -> anyhow::Result<Option<OwnedFd>> {
        // SAFETY: the display is that of the current context. The extension gives a file to the
        // caller once the commands that come before the sync object are flushed. A driver that
        // ran them on the CPU may have none to give, and then there is nothing left to end.
        unsafe {
            let sync = self
                .egl
                .create_sync(self.display, SYNC_NATIVE_FENCE, &[egl::ATTRIB_NONE])
                .context("no fence in OpenGL ES")?;
            gl.flush();
            let file = (self.duplicate)(self.display.as_ptr(), sync.as_ptr());
            self.egl.destroy_sync(self.display, sync)?;
            if file < 0 {
                gl.finish();
                return Ok(None);
            }
            Ok(Some(OwnedFd::from_raw_fd(file)))
        }
    }
}
