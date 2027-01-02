//! The rendering context of a core that draws with Vulkan, and the copy of its frames into a
//! texture of the host (ADR 0043).
//!
//! The core draws into images that it allocates itself, on a device of the GPU that the host
//! draws with. It hands one over with each frame, and the host has the GPU copy it into an
//! image whose memory the two APIs share, which the host's context reads as a texture.
//!
//! The copy and the host's reads are ordered on the GPU by fences, where both drivers can
//! share them. Without them the CPU waits for the one, then for the other.
#![allow(unsafe_code)]

mod device;
mod exchange;
mod fences;
mod shared;

use std::ffi::{CStr, c_void};
use std::num::NonZeroU32;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context as _, ensure};
use ash::{khr, vk};
use bathynomos_engine_io::egl::functions;
use glow::HasContext as _;
use khronos_egl as egl;

use self::device::Device;
use self::exchange::{Exchange, FRAMES, Handed, Picture};
use self::fences::Fences;
use self::shared::{Gl, SharedPicture};
use crate::libretro::HardwareContext;
use crate::libretro::vulkan::{
    Negotiation, RENDER_INTERFACE, RENDER_INTERFACE_VERSION, RenderInterface,
};

const COLOUR: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

/// The copy of one of the frames in flight.
struct Copy {
    commands: vk::CommandBuffer,
    fence: vk::Fence,
    /// The one that it waits for when the host read the picture before, and the one that it
    /// signals, with fences.
    read: vk::Semaphore,
    copied: vk::Semaphore,
    /// The GPU was given work that ends with the fence.
    submitted: bool,
}

/// Which API goes on with the texture, once the GPU has passed the fence if there is one.
enum Turn {
    /// Vulkan. The fence is that of the host's reads.
    Vulkan(Option<OwnedFd>),
    /// The host's context, which has not read the picture yet. The fence is that of the copy.
    Host(Option<OwnedFd>),
    /// The host's context, which reads the picture.
    Read,
}

/// The device a core draws with, and the texture its frames come in. Its owner drops it
/// before the host's EGL display.
pub struct VulkanContext {
    gl: Rc<Gl>,
    picture: SharedPicture,
    turn: Turn,
    fences: Option<Fences>,
    pool: vk::CommandPool,
    copies: [Copy; FRAMES],
    /// Which of the copies is that of the frame being run.
    index: usize,
    device: Rc<Device>,
    /// What the core calls, at an address that it keeps, and may until its device is gone.
    interface: Box<RenderInterface>,
    exchange: Box<Exchange>,
}

impl VulkanContext {
    /// Creates a device on the GPU of the host's context, which is current, as the core says
    /// in `negotiation`, and a texture of `size` pixels that they share.
    pub fn new(
        negotiation: Option<Negotiation>,
        size: (u32, u32),
    ) -> anyhow::Result<VulkanContext> {
        let egl = egl::Instance::new(egl::Static);
        // SAFETY: the host's context, of OpenGL ES 3, is current.
        let gl = unsafe { Gl::new(functions(&egl), |name| egl.get_proc_address(name)) }?;
        let gl = Rc::new(gl);
        let display = egl.get_current_display().context("no EGL display")?;
        let has_fences = fences::are_supported(&egl, display)?;
        let device = Rc::new(Device::new(negotiation, gl.ids(), has_fences)?);
        let fences = device
            .shares_fences
            .then(|| Fences::new(egl, display, &device))
            .transpose()?;
        let picture = SharedPicture::new(&device, &gl, size)?;
        let exchange = Box::new(Exchange::default());
        let interface = Box::new(interface(&device, &exchange));
        // SAFETY: the device is alive, and the pool is that of its queue.
        unsafe {
            let info = vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                .queue_family_index(device.family);
            let pool = device.raw.create_command_pool(&info, None)?;
            // From here on, dropping the context releases all that was made.
            let mut context = VulkanContext {
                gl,
                turn: Turn::Vulkan(None),
                fences,
                interface,
                exchange,
                picture,
                pool,
                copies: std::array::from_fn(|_| Copy {
                    commands: vk::CommandBuffer::null(),
                    fence: vk::Fence::null(),
                    read: vk::Semaphore::null(),
                    copied: vk::Semaphore::null(),
                    submitted: false,
                }),
                index: 0,
                device: Rc::clone(&device),
            };
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .command_buffer_count(1);
            for copy in &mut context.copies {
                let commands = device.raw.allocate_command_buffers(&info)?;
                copy.commands = *commands.first().context("no command buffer")?;
                copy.fence = device
                    .raw
                    .create_fence(&vk::FenceCreateInfo::default(), None)?;
                if device.shares_fences {
                    let mut exported =
                        vk::ExportSemaphoreCreateInfo::default().handle_types(fences::HANDLE);
                    let info = vk::SemaphoreCreateInfo::default();
                    copy.read = device.raw.create_semaphore(&info, None)?;
                    let info = info.push_next(&mut exported);
                    copy.copied = device.raw.create_semaphore(&info, None)?;
                }
            }
            Ok(context)
        }
    }

    /// Has the CPU wait until the GPU has ended the last copy of the current index.
    fn wait(&mut self) -> anyhow::Result<()> {
        let copy = &mut self.copies[self.index];
        if copy.submitted {
            // SAFETY: the fence is that of work given to the GPU, which ends it even when
            // the device is lost.
            unsafe {
                self.device
                    .raw
                    .wait_for_fences(&[copy.fence], true, u64::MAX)
            }
            .context("the GPU did not copy a frame")?;
            copy.submitted = false;
        }
        Ok(())
    }

    /// Records the copy of the first `size` pixels of `from`. Cores hand over a view of the
    /// image, in the format of the image: what the view would change is not applied.
    fn record(&self, from: &Picture, size: (u32, u32)) -> anyhow::Result<()> {
        ensure!(
            !matches!(
                from.format,
                vk::Format::R8G8B8A8_SRGB
                    | vk::Format::B8G8R8A8_SRGB
                    | vk::Format::A8B8G8R8_SRGB_PACK32
            ),
            "the core drew in the format {}, whose copy would change the colours",
            from.format.as_raw()
        );
        let commands = self.copies[self.index].commands;
        let into = self.picture.image();
        ensure!(
            [vk::QUEUE_FAMILY_IGNORED, self.device.family].contains(&from.family),
            "the core drew on another queue than the one it was given"
        );
        // In the general layout the core may read its image meanwhile, and it stays there.
        let read_in = if from.layout == vk::ImageLayout::GENERAL {
            vk::ImageLayout::GENERAL
        } else {
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL
        };
        let taken = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
            .old_layout(from.layout)
            .new_layout(read_in)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(from.image)
            .subresource_range(from.range);
        let given_back = vk::ImageMemoryBarrier::default()
            .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
            .old_layout(read_in)
            .new_layout(from.layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(from.image)
            .subresource_range(from.range);
        // What the texture held is not kept.
        let written = vk::ImageMemoryBarrier::default()
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(into)
            .subresource_range(COLOUR);
        // OpenGL ES is not told of the layout, which fences do not carry (ADR 0043).
        let released = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(shared::LAYOUT)
            .src_queue_family_index(self.device.family)
            .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
            .image(into)
            .subresource_range(COLOUR);
        let corners = [
            vk::Offset3D::default(),
            vk::Offset3D {
                x: i32::try_from(size.0)?,
                y: i32::try_from(size.1)?,
                z: 1,
            },
        ];
        let layer = |range: vk::ImageSubresourceRange| vk::ImageSubresourceLayers {
            aspect_mask: range.aspect_mask,
            mip_level: range.base_mip_level,
            base_array_layer: range.base_array_layer,
            layer_count: 1,
        };
        let blit = vk::ImageBlit::default()
            .src_subresource(layer(from.range))
            .src_offsets(corners)
            .dst_subresource(layer(COLOUR))
            .dst_offsets(corners);
        let device = &self.device.raw;
        let barrier = |before, after, images: &[vk::ImageMemoryBarrier<'_>]| {
            // SAFETY: the command buffer is being recorded, and the images are alive.
            unsafe {
                let flags = vk::DependencyFlags::empty();
                device.cmd_pipeline_barrier(commands, before, after, flags, &[], &[], images);
            }
        };
        // SAFETY: the GPU has ended the last work of this command buffer. The core keeps its
        // image until it is told that this frame has ended, and both hold `size` pixels.
        unsafe {
            device.begin_command_buffer(
                commands,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            barrier(
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                &[taken, written],
            );
            device.cmd_blit_image(
                commands,
                from.image,
                read_in,
                into,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[blit],
                vk::Filter::NEAREST,
            );
            barrier(
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::ALL_COMMANDS,
                &[given_back, released],
            );
            device.end_command_buffer(commands)?;
        }
        Ok(())
    }

    /// Gives the GPU what the core handed over, and the copy of its picture if it `copies`
    /// one. The fence is given even without either: it tells when all that the core gave the GPU
    /// by itself has ended.
    fn submit(&mut self, handed: &Handed, copies: bool) -> anyhow::Result<()> {
        let copy = &mut self.copies[self.index];
        let mut commands = handed.commands.clone();
        let mut awaited = Vec::new();
        let mut signalled = Vec::new();
        // libretro leaves the semaphores out when the core hands its commands over.
        if commands.is_empty() {
            awaited.extend_from_slice(&handed.semaphores);
        }
        if copies {
            commands.push(copy.commands);
            let turn = std::mem::replace(&mut self.turn, Turn::Vulkan(None));
            // Of a copy that the host never read, the CPU has waited for the end.
            if let (Some(fences), Turn::Vulkan(Some(read))) = (&self.fences, turn) {
                fences.import(read, copy.read)?;
                awaited.push(copy.read);
            }
            if self.fences.is_some() {
                signalled.push(copy.copied);
            }
        }
        if handed.signal != vk::Semaphore::null() {
            signalled.push(handed.signal);
        }
        let stages = vec![vk::PipelineStageFlags::ALL_COMMANDS; awaited.len()];
        let work = vk::SubmitInfo::default()
            .command_buffers(&commands)
            .wait_semaphores(&awaited)
            .wait_dst_stage_mask(&stages)
            .signal_semaphores(&signalled);
        let device = &self.device;
        // SAFETY: no work is under way with the fence, and the queue is locked. What the core
        // handed over is valid by its contract.
        unsafe {
            device.raw.reset_fences(&[copy.fence])?;
            self.exchange
                .queue
                .locked(|| device.raw.queue_submit(device.queue, &[work], copy.fence))
                .context("the GPU refused a frame")?;
        }
        copy.submitted = true;
        if copies {
            let fences = self.fences.as_ref();
            let fence = fences
                .map(|fences| fences.export(copy.copied))
                .transpose()?;
            self.turn = Turn::Host(fence.flatten());
        }
        Ok(())
    }
}

impl HardwareContext for VulkanContext {
    fn enter(&mut self) -> anyhow::Result<()> {
        if let Turn::Read = self.turn {
            self.turn = Turn::Vulkan(if let Some(fences) = &self.fences {
                fences.of_the_host(&self.gl.raw)?
            } else {
                // SAFETY: the host's context is current.
                unsafe { self.gl.raw.finish() };
                None
            });
        }
        // The core may use again what it used at the last frame of this index.
        self.index = (self.index + 1) % FRAMES;
        self.wait()?;
        self.exchange.set_index(self.index);
        Ok(())
    }

    fn leave(&mut self) -> anyhow::Result<()> {
        if let Turn::Host(copied) = &mut self.turn {
            let copied = copied.take();
            match (&self.fences, copied) {
                (Some(fences), Some(copied)) => fences.hold_back_the_host(copied)?,
                // The copy has ended already.
                (Some(_), None) => {}
                (None, _) => self.wait()?,
            }
            self.turn = Turn::Read;
        }
        Ok(())
    }

    fn framebuffer(&self) -> Option<NonZeroU32> {
        None
    }

    fn render_interface(&self) -> *const c_void {
        (&raw const *self.interface).cast()
    }

    fn present(&mut self, size: Option<(u32, u32)>) -> anyhow::Result<bool> {
        // For a core that presents two pictures in one frame.
        self.wait()?;
        let handed = match size {
            Some(_) => self.exchange.take(),
            None => self.exchange.take_repeated(),
        };
        let drawn = handed.picture.zip(size);
        if let Some((picture, size)) = &drawn {
            self.record(picture, *size)?;
        }
        let copies = drawn.is_some();
        self.submit(&handed, copies)?;
        Ok(copies)
    }

    fn texture(&self) -> NonZeroU32 {
        self.picture.texture()
    }

    fn size(&self) -> (u32, u32) {
        self.picture.size()
    }

    /// The core gives its work to the GPU by itself, where nothing tells it apart.
    fn drawing_time(&mut self) -> Option<Duration> {
        None
    }

    /// The core has the functions of Vulkan from its interface.
    fn proc_address(&self, _name: &CStr) -> *const c_void {
        std::ptr::null()
    }
}

impl Drop for VulkanContext {
    fn drop(&mut self) {
        let device = &self.device.raw;
        // SAFETY: the core has released its context, and the GPU ends what it was given before
        // the objects of its work go. Destroying a null object does nothing.
        unsafe {
            if let Err(error) = self.exchange.queue.locked(|| device.device_wait_idle()) {
                tracing::warn!(%error, "the GPU did not end its work");
            }
            for copy in &self.copies {
                device.destroy_fence(copy.fence, None);
                device.destroy_semaphore(copy.read, None);
                device.destroy_semaphore(copy.copied, None);
            }
            device.destroy_command_pool(self.pool, None);
        }
    }
}

/// What the core draws through. `exchange` must outlive its use.
fn interface(device: &Device, exchange: &Exchange) -> RenderInterface {
    RenderInterface {
        interface_type: RENDER_INTERFACE,
        interface_version: RENDER_INTERFACE_VERSION,
        handle: (&raw const *exchange).cast_mut().cast(),
        instance: device.instance.raw.handle(),
        gpu: device.gpu,
        device: device.raw.handle(),
        get_device_proc_addr: device.instance.raw.fp_v1_0().get_device_proc_addr,
        get_instance_proc_addr: device.instance.entry.static_fn().get_instance_proc_addr,
        queue: device.queue,
        queue_index: device.family,
        set_image: exchange::set_image,
        get_sync_index: exchange::sync_index,
        get_sync_index_mask: exchange::sync_index_mask,
        set_command_buffers: exchange::set_command_buffers,
        wait_sync_index: exchange::wait_sync_index,
        lock_queue: exchange::lock_queue,
        unlock_queue: exchange::unlock_queue,
        set_signal_semaphore: exchange::set_signal_semaphore,
    }
}

/// What the two APIs need of the device to share memory, and to wait for each other.
const SHARED_MEMORY: &CStr = khr::external_memory_fd::NAME;
const SHARED_FENCES: &CStr = khr::external_semaphore_fd::NAME;

#[cfg(test)]
mod tests;
