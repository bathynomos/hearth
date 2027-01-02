//! The subset of `libretro_vulkan.h` that the host implements: version 5 of the interface a
//! core draws through, and version 1 of the one by which it creates its device.

use std::ffi::{c_char, c_uint, c_void};

use ash::vk;

/// `RETRO_HW_RENDER_INTERFACE_VULKAN`.
pub const RENDER_INTERFACE: c_uint = 0;
pub const RENDER_INTERFACE_VERSION: c_uint = 5;
/// `RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN`.
pub const NEGOTIATION_INTERFACE: c_uint = 0;

/// `struct retro_vulkan_image`.
#[repr(C)]
pub struct Image {
    pub image_view: vk::ImageView,
    pub image_layout: vk::ImageLayout,
    pub create_info: vk::ImageViewCreateInfo<'static>,
}

/// `struct retro_vulkan_context`.
#[repr(C)]
#[derive(Default)]
pub struct DeviceContext {
    pub gpu: vk::PhysicalDevice,
    pub device: vk::Device,
    pub queue: vk::Queue,
    pub queue_family_index: u32,
    pub presentation_queue: vk::Queue,
    pub presentation_queue_family_index: u32,
}

/// `retro_vulkan_create_device_t`.
pub type CreateDeviceFn = unsafe extern "C" fn(
    context: *mut DeviceContext,
    instance: vk::Instance,
    gpu: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
    get_instance_proc_addr: vk::PFN_vkGetInstanceProcAddr,
    required_device_extensions: *const *const c_char,
    num_required_device_extensions: c_uint,
    required_device_layers: *const *const c_char,
    num_required_device_layers: c_uint,
    required_features: *const vk::PhysicalDeviceFeatures,
) -> bool;

/// The fields of version 1 of `struct retro_hw_render_context_negotiation_interface_vulkan`,
/// which start those of the versions after it. Its functions are called outside of any call
/// of libretro: what they ask of the environment is refused.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Negotiation {
    pub interface_type: c_uint,
    pub interface_version: c_uint,
    /// May return null.
    pub get_application_info: Option<unsafe extern "C" fn() -> *const vk::ApplicationInfo<'static>>,
    pub create_device: Option<CreateDeviceFn>,
    /// Releases what the core made beside its device, before the host destroys that one.
    pub destroy_device: Option<unsafe extern "C" fn()>,
}

/// `struct retro_hw_render_interface_vulkan`.
#[repr(C)]
pub struct RenderInterface {
    pub interface_type: c_uint,
    pub interface_version: c_uint,
    /// Given back to each of the functions below.
    pub handle: *mut c_void,
    pub instance: vk::Instance,
    pub gpu: vk::PhysicalDevice,
    pub device: vk::Device,
    pub get_device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
    pub get_instance_proc_addr: vk::PFN_vkGetInstanceProcAddr,
    pub queue: vk::Queue,
    pub queue_index: c_uint,
    pub set_image: unsafe extern "C" fn(
        handle: *mut c_void,
        image: *const Image,
        num_semaphores: u32,
        semaphores: *const vk::Semaphore,
        src_queue_family: u32,
    ),
    pub get_sync_index: unsafe extern "C" fn(handle: *mut c_void) -> u32,
    pub get_sync_index_mask: unsafe extern "C" fn(handle: *mut c_void) -> u32,
    pub set_command_buffers:
        unsafe extern "C" fn(handle: *mut c_void, num_cmd: u32, cmd: *const vk::CommandBuffer),
    pub wait_sync_index: unsafe extern "C" fn(handle: *mut c_void),
    pub lock_queue: unsafe extern "C" fn(handle: *mut c_void),
    pub unlock_queue: unsafe extern "C" fn(handle: *mut c_void),
    pub set_signal_semaphore: unsafe extern "C" fn(handle: *mut c_void, semaphore: vk::Semaphore),
}
