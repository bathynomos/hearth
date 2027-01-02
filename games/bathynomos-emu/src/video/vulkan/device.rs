//! The device a core draws with, on the GPU of the host.

use std::ffi::{CStr, c_char};
use std::ptr;

use anyhow::{Context as _, bail, ensure};
use ash::{Entry, vk};

use super::shared::Ids;
use super::{SHARED_FENCES, SHARED_MEMORY, fences};
use crate::libretro::vulkan::{CreateDeviceFn, DeviceContext, Negotiation};

/// What the host needs, whatever the core asks for: it has the queries about what can be
/// shared.
const LEAST_VERSION: u32 = vk::API_VERSION_1_1;

pub struct Instance {
    pub raw: ash::Instance,
    // Holds the loader, whose functions the instance calls.
    pub entry: Entry,
}

impl Instance {
    fn new(negotiation: Option<Negotiation>) -> anyhow::Result<Instance> {
        // SAFETY: this loads the Vulkan loader of the system, whose initialization has no
        // requirement of its own.
        let entry = unsafe { Entry::load() }.context("no Vulkan loader")?;
        let asked = negotiation
            .and_then(|negotiation| negotiation.get_application_info)
            // SAFETY: libretro lets the host call this before the device is created, and has
            // what it returns, unless it is null, last until then.
            .and_then(|get| unsafe { get().as_ref() });
        let mut application = asked.copied().unwrap_or_default();
        application.api_version = application.api_version.max(LEAST_VERSION);
        let info = vk::InstanceCreateInfo::default().application_info(&application);
        // SAFETY: `info` and what it points to are valid during the call.
        let raw = unsafe { entry.create_instance(&info, None) }.context("cannot start Vulkan")?;
        Ok(Instance { raw, entry })
    }

    /// The GPU that the driver of the host's context names `ids`.
    fn gpu(&self, ids: Ids) -> anyhow::Result<vk::PhysicalDevice> {
        // SAFETY: the instance is alive, and so are its devices.
        let gpus = unsafe { self.raw.enumerate_physical_devices() }.context("no GPU")?;
        gpus.into_iter()
            .find(|&gpu| {
                // SAFETY: as above. The second query is there from the version of the first on.
                unsafe {
                    let version = self.raw.get_physical_device_properties(gpu).api_version;
                    if version < LEAST_VERSION {
                        return false;
                    }
                    let mut found = vk::PhysicalDeviceIDProperties::default();
                    let mut properties =
                        vk::PhysicalDeviceProperties2::default().push_next(&mut found);
                    self.raw
                        .get_physical_device_properties2(gpu, &mut properties);
                    (found.device_uuid, found.driver_uuid) == (ids.device, ids.driver)
                }
            })
            .context("the GPU of the host has no Vulkan driver that shares memory with it")
    }

    fn has_extension(&self, gpu: vk::PhysicalDevice, name: &CStr) -> anyhow::Result<bool> {
        // SAFETY: the instance is alive, and the GPU is one of its devices.
        let extensions = unsafe { self.raw.enumerate_device_extension_properties(gpu) }?;
        Ok(extensions
            .iter()
            .any(|extension| extension.extension_name_as_c_str() == Ok(name)))
    }

    /// Whether the GPU gives its fences to another API and takes those of one.
    fn shares_fences(&self, gpu: vk::PhysicalDevice) -> anyhow::Result<bool> {
        const BOTH_WAYS: vk::ExternalSemaphoreFeatureFlags =
            vk::ExternalSemaphoreFeatureFlags::from_raw(
                vk::ExternalSemaphoreFeatureFlags::EXPORTABLE.as_raw()
                    | vk::ExternalSemaphoreFeatureFlags::IMPORTABLE.as_raw(),
            );

        let asked = vk::PhysicalDeviceExternalSemaphoreInfo::default().handle_type(fences::HANDLE);
        let mut shared = vk::ExternalSemaphoreProperties::default();
        // SAFETY: the instance is alive and has the version of this query.
        unsafe {
            self.raw
                .get_physical_device_external_semaphore_properties(gpu, &asked, &mut shared);
        }
        let features = shared.external_semaphore_features;
        Ok(features.contains(BOTH_WAYS) && self.has_extension(gpu, SHARED_FENCES)?)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the device made from the instance went before it.
        unsafe { self.raw.destroy_instance(None) };
    }
}

pub struct Device {
    pub raw: ash::Device,
    pub gpu: vk::PhysicalDevice,
    /// The one that the core draws with and that the host copies with.
    pub queue: vk::Queue,
    pub family: u32,
    /// Its fences can order the work of another API.
    pub shares_fences: bool,
    /// Has the core release what it made beside the device.
    release: Option<unsafe extern "C" fn()>,
    // Dropped after the device.
    pub instance: Instance,
}

impl Device {
    /// Creates a device of the GPU `ids` as the core says in `negotiation`, with fences
    /// that it shares if the host `has_fences` and the GPU has them.
    pub fn new(
        negotiation: Option<Negotiation>,
        ids: Ids,
        has_fences: bool,
    ) -> anyhow::Result<Device> {
        let instance = Instance::new(negotiation)?;
        let gpu = instance.gpu(ids)?;
        ensure!(
            instance.has_extension(gpu, SHARED_MEMORY)?,
            "the GPU lacks {SHARED_MEMORY:?}"
        );
        let shares_fences = has_fences && instance.shares_fences(gpu)?;
        let mut extensions = vec![SHARED_MEMORY.as_ptr()];
        if shares_fences {
            extensions.push(SHARED_FENCES.as_ptr());
        }
        let by_core = negotiation
            .and_then(|negotiation| negotiation.create_device)
            .and_then(|create| create_by_core(create, &instance, gpu, &extensions));
        let (context, release) = match by_core {
            Some(context) => (context, negotiation.and_then(|core| core.destroy_device)),
            None => (create(&instance, gpu, &extensions)?, None),
        };
        // SAFETY: the device was created from this instance.
        let raw = unsafe { ash::Device::load(instance.raw.fp_v1_0(), context.device) };
        let device = Device {
            raw,
            gpu,
            queue: context.queue,
            family: context.queue_family_index,
            shares_fences,
            release,
            instance,
        };
        ensure!(context.gpu == gpu, "the core chose another GPU");
        Ok(device)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: nothing of the host's is left on the device, and the core releases what it
        // made there before.
        unsafe {
            if let Some(release) = self.release {
                release();
            }
            self.raw.destroy_device(None);
        }
    }
}

/// Has the core create its device of `gpu`, or returns `None` if it leaves that to the host.
fn create_by_core(
    create: CreateDeviceFn,
    instance: &Instance,
    gpu: vk::PhysicalDevice,
    extensions: &[*const c_char],
) -> Option<DeviceContext> {
    let mut context = DeviceContext::default();
    // SAFETY: the instance and the GPU are alive, and the rest lives through the call. There
    // is no surface: the host shows the picture.
    let created = unsafe {
        create(
            &mut context,
            instance.raw.handle(),
            gpu,
            vk::SurfaceKHR::null(),
            instance.entry.static_fn().get_instance_proc_addr,
            extensions.as_ptr(),
            extensions.len() as u32,
            ptr::null(),
            0,
            &vk::PhysicalDeviceFeatures::default(),
        )
    };
    created.then_some(context)
}

/// Creates a device of `gpu` with one queue that draws and computes.
fn create(
    instance: &Instance,
    gpu: vk::PhysicalDevice,
    extensions: &[*const c_char],
) -> anyhow::Result<DeviceContext> {
    const WORK: vk::QueueFlags = vk::QueueFlags::from_raw(
        vk::QueueFlags::GRAPHICS.as_raw() | vk::QueueFlags::COMPUTE.as_raw(),
    );

    // SAFETY: the instance and the GPU are alive.
    let families = unsafe {
        instance
            .raw
            .get_physical_device_queue_family_properties(gpu)
    };
    let Some(family) = (0..)
        .zip(&families)
        .find_map(|(index, family)| family.queue_flags.contains(WORK).then_some(index))
    else {
        bail!("the GPU has no queue that draws and computes");
    };
    let queues = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(family)
        .queue_priorities(&[1.0])];
    let info = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queues)
        .enabled_extension_names(extensions);
    // SAFETY: the GPU has the extensions and the queue, and `info` is valid during the call.
    unsafe {
        let device = instance
            .raw
            .create_device(gpu, &info, None)
            .context("no Vulkan device")?;
        Ok(DeviceContext {
            gpu,
            device: device.handle(),
            queue: device.get_device_queue(family, 0),
            queue_family_index: family,
            ..DeviceContext::default()
        })
    }
}
