//! A core's pictures in Vulkan and the host's reads of them, on a headless context like the
//! one the host draws its window with.

use std::ffi::{c_char, c_uint};

use super::*;
use crate::libretro::HardwareFrame;
use crate::libretro::vulkan::{DeviceContext, Image};
use crate::video::headless::Headless;
use crate::video::layout::Rect;

const SIZE: (u32, u32) = (40, 48);
const WHOLE: Rect = Rect {
    x: 0,
    y: 0,
    width: SIZE.0,
    height: SIZE.1,
};
/// The upper part of the pictures is red, and the lower one of another colour.
const UPPER: u32 = 24;
const RED: [u8; 4] = [255, 0, 0, 255];

/// How the core has the host wait for what it draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Handing {
    /// It gives the commands to the GPU by itself, and a semaphore to the host.
    Semaphore,
    /// It leaves the commands to the host.
    Commands,
}

/// A core that draws its pictures, in blue, green, red, alpha, through the interface alone.
struct TestCore {
    interface: *const RenderInterface,
    device: ash::Device,
    pool: vk::CommandPool,
    frames: Vec<TestFrame>,
    pixels: vk::Buffer,
    pixels_memory: vk::DeviceMemory,
}

struct TestFrame {
    image: vk::Image,
    memory: vk::DeviceMemory,
    commands: vk::CommandBuffer,
    drawn: vk::Semaphore,
}

/// The first memory of a software driver, on which these tests run, is the CPU's too.
const MEMORY_KIND: u32 = 0;

impl TestCore {
    fn new(context: &VulkanContext) -> anyhow::Result<TestCore> {
        let interface = &raw const *context.interface;
        // SAFETY: the interface is that of a live context.
        unsafe {
            let &RenderInterface {
                device,
                queue_index,
                ..
            } = &*interface;
            let device = ash::Device::load(context.device.instance.raw.fp_v1_0(), device);
            let pool = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(queue_index),
                None,
            )?;
            let allocate = |needed: vk::MemoryRequirements| {
                device.allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(needed.size)
                        .memory_type_index(MEMORY_KIND),
                    None,
                )
            };
            let info = vk::BufferCreateInfo::default()
                .size(u64::from(SIZE.0 * SIZE.1) * 4 * FRAMES as u64)
                .usage(vk::BufferUsageFlags::TRANSFER_SRC);
            let pixels = device.create_buffer(&info, None)?;
            let pixels_memory = allocate(device.get_buffer_memory_requirements(pixels))?;
            device.bind_buffer_memory(pixels, pixels_memory, 0)?;
            let commands = device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(FRAMES as u32),
            )?;
            let mut frames = Vec::new();
            for commands in commands {
                let info = vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::B8G8R8A8_UNORM)
                    .extent(vk::Extent3D {
                        width: SIZE.0,
                        height: SIZE.1,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(
                        vk::ImageUsageFlags::TRANSFER_SRC
                            | vk::ImageUsageFlags::TRANSFER_DST
                            | vk::ImageUsageFlags::SAMPLED,
                    );
                let image = device.create_image(&info, None)?;
                let memory = allocate(device.get_image_memory_requirements(image))?;
                device.bind_image_memory(image, memory, 0)?;
                frames.push(TestFrame {
                    image,
                    memory,
                    commands,
                    drawn: device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?,
                });
            }
            Ok(TestCore {
                interface,
                device,
                pool,
                frames,
                pixels,
                pixels_memory,
            })
        }
    }

    /// Draws a picture whose lower part is `lower`, and hands it over in `layout`.
    fn draw(
        &self,
        lower: [u8; 4],
        handing: Handing,
        layout: vk::ImageLayout,
    ) -> anyhow::Result<()> {
        // SAFETY: the interface is that of a live context, which is entered: the GPU has ended
        // the last work of this index.
        unsafe {
            let interface = &*self.interface;
            let handle = interface.handle;
            (interface.wait_sync_index)(handle);
            let index = (interface.get_sync_index)(handle);
            anyhow::ensure!((interface.get_sync_index_mask)(handle) >> index & 1 == 1);
            let frame = &self.frames[index as usize];
            let length = u64::from(SIZE.0 * SIZE.1) * 4;
            let offset = u64::from(index) * length;
            let flags = vk::MemoryMapFlags::empty();
            let pixels = (self.device).map_memory(self.pixels_memory, offset, length, flags)?;
            let pixels =
                std::slice::from_raw_parts_mut(pixels.cast::<[u8; 4]>(), length as usize / 4);
            for (row, pixels) in pixels.chunks_mut(SIZE.0 as usize).enumerate() {
                let [red, green, blue, alpha] = if (row as u32) < UPPER { RED } else { lower };
                pixels.fill([blue, green, red, alpha]);
            }
            self.device.unmap_memory(self.pixels_memory);
            self.record(frame, offset, layout)?;

            let semaphores = match handing {
                Handing::Semaphore => {
                    (interface.lock_queue)(handle);
                    let submitted = self.device.queue_submit(
                        interface.queue,
                        &[vk::SubmitInfo::default()
                            .command_buffers(&[frame.commands])
                            .signal_semaphores(&[frame.drawn])],
                        vk::Fence::null(),
                    );
                    (interface.unlock_queue)(handle);
                    submitted?;
                    vec![frame.drawn]
                }
                Handing::Commands => {
                    (interface.set_command_buffers)(handle, 1, &frame.commands);
                    Vec::new()
                }
            };
            let image = Image {
                image_view: vk::ImageView::null(),
                image_layout: layout,
                create_info: vk::ImageViewCreateInfo::default()
                    .image(frame.image)
                    .format(vk::Format::B8G8R8A8_UNORM)
                    .subresource_range(COLOUR),
            };
            (interface.set_image)(
                handle,
                &image,
                semaphores.len() as u32,
                semaphores.as_ptr(),
                vk::QUEUE_FAMILY_IGNORED,
            );
        }
        Ok(())
    }

    /// Records the copy of the pixels at `offset` into the image of `frame`.
    unsafe fn record(
        &self,
        frame: &TestFrame,
        offset: u64,
        layout: vk::ImageLayout,
    ) -> anyhow::Result<()> {
        let barrier = vk::ImageMemoryBarrier::default()
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(frame.image)
            .subresource_range(COLOUR);
        let ready = barrier
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        let drawn = barrier
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(layout);
        let all = vk::PipelineStageFlags::ALL_COMMANDS;
        let none = vk::DependencyFlags::empty();
        // SAFETY: the GPU has ended the last work of these commands.
        unsafe {
            let (device, commands) = (&self.device, frame.commands);
            device.begin_command_buffer(commands, &vk::CommandBufferBeginInfo::default())?;
            device.cmd_pipeline_barrier(commands, all, all, none, &[], &[], &[ready]);
            device.cmd_copy_buffer_to_image(
                commands,
                self.pixels,
                frame.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[vk::BufferImageCopy::default()
                    .buffer_offset(offset)
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D {
                        width: SIZE.0,
                        height: SIZE.1,
                        depth: 1,
                    })],
            );
            device.cmd_pipeline_barrier(commands, all, all, none, &[], &[], &[drawn]);
            device.end_command_buffer(commands)?;
        }
        Ok(())
    }
}

impl Drop for TestCore {
    fn drop(&mut self) {
        // SAFETY: the context is alive, and the GPU ends its work first.
        unsafe {
            let _ = self.device.device_wait_idle();
            for frame in &self.frames {
                self.device.destroy_image(frame.image, None);
                self.device.free_memory(frame.memory, None);
                self.device.destroy_semaphore(frame.drawn, None);
            }
            self.device.destroy_buffer(self.pixels, None);
            self.device.free_memory(self.pixels_memory, None);
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}

/// Runs a frame in which the core does `f`, and returns what the host then reads, top row
/// first, if the core drew.
fn run(
    host: &Headless,
    context: &mut VulkanContext,
    f: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<Option<Vec<[u8; 4]>>> {
    context.enter()?;
    f()?;
    let is_new = context.present(Some(SIZE))?;
    context.leave()?;
    is_new
        .then(|| host.read(&frame(context), WHOLE))
        .transpose()
}

fn frame(context: &VulkanContext) -> HardwareFrame {
    HardwareFrame {
        texture: context.texture(),
        size: SIZE,
        bottom_left_origin: false,
    }
}

fn picture(lower: [u8; 4]) -> Vec<[u8; 4]> {
    let count = |rows: u32| (SIZE.0 * rows) as usize;
    [vec![RED; count(UPPER)], vec![lower; count(SIZE.1 - UPPER)]].concat()
}

/// The GPU orders the two APIs by itself, in the tests below too. Mesa's software drivers can
/// since version 26, with Zink for OpenGL ES: `ci.yml` runs them there.
#[test]
#[ignore = "needs drivers that share fences"]
fn the_cpu_waits_for_neither_api() -> anyhow::Result<()> {
    let _host = Headless::new()?;
    assert!(VulkanContext::new(None, SIZE)?.fences.is_some());
    Ok(())
}

#[test]
fn each_picture_reaches_the_host_upright_and_in_its_colours() -> anyhow::Result<()> {
    let host = Headless::new()?;
    let mut context = VulkanContext::new(None, SIZE)?;
    let core = TestCore::new(&context)?;
    for number in 0..20 {
        let lower = [0, 10 * number, 255 - number, 255];
        let handing = if number % 3 == 0 {
            Handing::Commands
        } else {
            Handing::Semaphore
        };
        let layout = if number % 2 == 0 {
            vk::ImageLayout::GENERAL
        } else {
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
        };
        let seen = run(&host, &mut context, || core.draw(lower, handing, layout))?;
        assert!(seen == Some(picture(lower)), "picture {number}");
    }
    Ok(())
}

#[test]
fn a_frame_without_a_new_picture_copies_nothing() -> anyhow::Result<()> {
    let host = Headless::new()?;
    let mut context = VulkanContext::new(None, SIZE)?;
    let core = TestCore::new(&context)?;
    let general = vk::ImageLayout::GENERAL;
    let draw = |lower| core.draw(lower, Handing::Semaphore, general);
    let blue = [0, 0, 255, 255];
    assert!(run(&host, &mut context, || Ok(()))?.is_none());
    assert_eq!(
        run(&host, &mut context, || draw(blue))?,
        Some(picture(blue))
    );
    for _ in 0..3 {
        assert!(run(&host, &mut context, || Ok(()))?.is_none());
    }
    assert_eq!(run(&host, &mut context, || draw(RED))?, Some(picture(RED)));
    Ok(())
}

#[test]
fn of_two_pictures_in_a_frame_the_host_reads_the_last() -> anyhow::Result<()> {
    let host = Headless::new()?;
    let mut context = VulkanContext::new(None, SIZE)?;
    let core = TestCore::new(&context)?;
    for _ in 0..4 {
        context.enter()?;
        for lower in [RED, [0, 0, 255, 255]] {
            core.draw(lower, Handing::Commands, vk::ImageLayout::GENERAL)?;
            assert!(context.present(Some(SIZE))?);
            // The core draws both pictures in the image of this frame.
            // SAFETY: the device is alive, and no other thread uses it.
            unsafe { core.device.device_wait_idle() }?;
        }
        context.leave()?;
        let seen = host.read(&frame(&context), WHOLE)?;
        assert_eq!(seen, picture([0, 0, 255, 255]));
    }
    Ok(())
}

#[test]
fn a_repeated_frame_signals_the_semaphore_of_the_core() -> anyhow::Result<()> {
    let _host = Headless::new()?;
    let mut context = VulkanContext::new(None, SIZE)?;
    let core = TestCore::new(&context)?;
    context.enter()?;
    // SAFETY: the interface is that of the context above, whose device is alive.
    unsafe {
        let semaphore =
            (core.device).create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
        let interface = &*core.interface;
        (interface.set_signal_semaphore)(interface.handle, semaphore);
        assert!(!context.present(None)?);
        context.leave()?;
        let fence = core
            .device
            .create_fence(&vk::FenceCreateInfo::default(), None)?;
        let work = vk::SubmitInfo::default()
            .wait_semaphores(std::slice::from_ref(&semaphore))
            .wait_dst_stage_mask(&[vk::PipelineStageFlags::ALL_COMMANDS]);
        (core.device).queue_submit(interface.queue, &[work], fence)?;
        core.device
            .wait_for_fences(&[fence], true, 10_000_000_000)?;
        core.device.destroy_fence(fence, None);
        core.device.destroy_semaphore(semaphore, None);
    }
    Ok(())
}

/// Creates no device, as a core may.
unsafe extern "C" fn decline(
    _: *mut DeviceContext,
    _: vk::Instance,
    _: vk::PhysicalDevice,
    _: vk::SurfaceKHR,
    _: vk::PFN_vkGetInstanceProcAddr,
    _: *const *const c_char,
    _: c_uint,
    _: *const *const c_char,
    _: c_uint,
    _: *const vk::PhysicalDeviceFeatures,
) -> bool {
    false
}

#[test]
fn the_host_creates_the_device_of_a_core_that_declines() -> anyhow::Result<()> {
    unsafe extern "C" fn no_information() -> *const vk::ApplicationInfo<'static> {
        std::ptr::null()
    }
    unsafe extern "C" fn release() {
        unreachable!("the core created no device");
    }

    let host = Headless::new()?;
    let negotiation = Negotiation {
        interface_type: 0,
        interface_version: 1,
        get_application_info: Some(no_information),
        create_device: Some(decline),
        destroy_device: Some(release),
    };
    let mut context = VulkanContext::new(Some(negotiation), SIZE)?;
    let core = TestCore::new(&context)?;
    let seen = run(&host, &mut context, || {
        core.draw(RED, Handing::Commands, vk::ImageLayout::GENERAL)
    })?;
    assert_eq!(seen, Some(picture(RED)));
    Ok(())
}

#[test]
fn a_picture_handed_over_before_a_repeated_frame_comes_with_the_next() -> anyhow::Result<()> {
    let host = Headless::new()?;
    let mut context = VulkanContext::new(None, SIZE)?;
    let core = TestCore::new(&context)?;
    context.enter()?;
    core.draw(RED, Handing::Semaphore, vk::ImageLayout::GENERAL)?;
    assert!(!context.present(None)?);
    context.leave()?;
    let seen = run(&host, &mut context, || Ok(()))?;
    assert_eq!(seen, Some(picture(RED)));
    Ok(())
}
