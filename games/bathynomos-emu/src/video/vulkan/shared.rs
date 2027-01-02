//! The image whose memory Vulkan and the host's context share.
//!
//! `glow` has none of the functions of the extension of OpenGL ES that takes the memory of
//! another API (`GL_EXT_memory_object_fd`).

use std::num::NonZeroU32;
use std::rc::Rc;

use anyhow::{Context as _, ensure};
use ash::{khr, vk};
use glow::HasContext as _;

use super::device::Device;

/// The layout in which the host's context reads the image.
pub const LAYOUT: vk::ImageLayout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;

const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
const TILING: vk::ImageTiling = vk::ImageTiling::OPTIMAL;
/// The host's driver does not know how its texture will be used: the extension has it expect
/// every use that the format allows.
const USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw()
        | vk::ImageUsageFlags::SAMPLED.as_raw()
        | vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::INPUT_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::STORAGE.as_raw(),
);

const DEVICE_UUID: u32 = 0x9597;
const DRIVER_UUID: u32 = 0x9598;
const DEDICATED_MEMORY_OBJECT: u32 = 0x9581;
const HANDLE_TYPE_OPAQUE_FD: u32 = 0x9586;

/// What tells a GPU and its driver from the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids {
    pub device: [u8; vk::UUID_SIZE],
    pub driver: [u8; vk::UUID_SIZE],
}

/// For so many objects: writes their names, or deletes those.
type GenerateFn = unsafe extern "system" fn(i32, *mut u32);
type DeleteFn = unsafe extern "system" fn(i32, *const u32);
type ImportMemoryFn = unsafe extern "system" fn(u32, u64, u32, i32);
type SetParameterFn = unsafe extern "system" fn(u32, u32, *const i32);
type StoreTextureFn = unsafe extern "system" fn(u32, i32, u32, i32, i32, u32, u64);
type GetBytesFn = unsafe extern "system" fn(u32, *mut u8);
type GetIndexedBytesFn = unsafe extern "system" fn(u32, u32, *mut u8);

/// The functions of the host's context, which is current whenever one is called.
pub struct Gl {
    pub raw: glow::Context,
    ids: Ids,
    create_memory: GenerateFn,
    delete_memory: DeleteFn,
    set_memory_parameter: SetParameterFn,
    import_memory: ImportMemoryFn,
    store_texture: StoreTextureFn,
}

impl Gl {
    /// Finds the functions with `load`, and which GPU the context draws with.
    ///
    /// # Safety
    /// A context of OpenGL ES 3 with the functions of `gl` is current, and `load` returns its
    /// functions.
    pub unsafe fn new(
        gl: glow::Context,
        load: impl Fn(&str) -> Option<extern "system" fn()>,
    ) -> anyhow::Result<Gl> {
        macro_rules! function {
            ($name:literal: $type:ty) => {
                // SAFETY: the specification of the extension, whose presence is checked first,
                // gives the function this signature.
                unsafe {
                    std::mem::transmute::<extern "system" fn(), $type>(
                        load($name).with_context(|| format!("no {}", $name))?,
                    )
                }
            };
        }
        let has = |extension: &str| gl.supported_extensions().contains(extension);
        ensure!(
            has("GL_EXT_memory_object") && has("GL_EXT_memory_object_fd"),
            "OpenGL ES cannot take the memory of Vulkan"
        );
        let driver_id = function!("glGetUnsignedBytevEXT": GetBytesFn);
        let device_id = function!("glGetUnsignedBytei_vEXT": GetIndexedBytesFn);
        let mut ids = Ids {
            device: [0; vk::UUID_SIZE],
            driver: [0; vk::UUID_SIZE],
        };
        // SAFETY: the context is current, and writes an identifier of `UUID_SIZE` bytes. A
        // context has one GPU at least.
        unsafe {
            device_id(DEVICE_UUID, 0, ids.device.as_mut_ptr());
            driver_id(DRIVER_UUID, ids.driver.as_mut_ptr());
        }
        Ok(Gl {
            create_memory: function!("glCreateMemoryObjectsEXT": GenerateFn),
            delete_memory: function!("glDeleteMemoryObjectsEXT": DeleteFn),
            set_memory_parameter: function!("glMemoryObjectParameterivEXT": SetParameterFn),
            import_memory: function!("glImportMemoryFdEXT": ImportMemoryFn),
            store_texture: function!("glTexStorageMem2DEXT": StoreTextureFn),
            raw: gl,
            ids,
        })
    }

    pub fn ids(&self) -> Ids {
        self.ids
    }

    /// Fails with the error of the last calls, if they made one.
    fn check(&self, what: &'static str) -> anyhow::Result<()> {
        // SAFETY: the context is current.
        let error = unsafe { self.raw.get_error() };
        ensure!(error == glow::NO_ERROR, "{what} ({error:#x})");
        Ok(())
    }
}

pub struct SharedPicture {
    size: (u32, u32),
    image: vk::Image,
    memory: vk::DeviceMemory,
    texture: Option<glow::Texture>,
    memory_object: u32,
    gl: Rc<Gl>,
    device: Rc<Device>,
}

impl SharedPicture {
    /// Creates an image of `size` pixels, and the texture of its memory in the host's
    /// context.
    pub fn new(
        device: &Rc<Device>,
        gl: &Rc<Gl>,
        size: (u32, u32),
    ) -> anyhow::Result<SharedPicture> {
        ensure_shareable(device, size)?;
        // From here on, dropping the picture releases all that was made.
        let mut picture = SharedPicture {
            size,
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            texture: None,
            memory_object: 0,
            gl: Rc::clone(gl),
            device: Rc::clone(device),
        };
        let (allocated, file) = picture.allocate()?;
        picture.import(allocated, file)?;
        Ok(picture)
    }

    /// Creates the image and its memory. Returns the size of that, and a file descriptor for
    /// it.
    fn allocate(&mut self) -> anyhow::Result<(u64, i32)> {
        let device = &self.device;
        let mut shared = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMAT)
            .extent(vk::Extent3D {
                width: self.size.0,
                height: self.size.1,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(TILING)
            .usage(USAGE)
            .push_next(&mut shared);
        // SAFETY: the device is alive, can share such an image, and the GPU is its own.
        unsafe {
            self.image = device.raw.create_image(&info, None)?;
            let needed = device.raw.get_image_memory_requirements(self.image);
            let memory = device
                .instance
                .raw
                .get_physical_device_memory_properties(device.gpu);
            let kinds = memory.memory_types_as_slice();
            let usable = |kind: &u32| needed.memory_type_bits >> kind & 1 != 0;
            let is_fast = |kind: &u32| {
                kinds[*kind as usize]
                    .property_flags
                    .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            };
            let all = 0..memory.memory_type_count;
            let kind = all
                .clone()
                .filter(usable)
                .find(is_fast)
                .or_else(|| all.clone().find(usable))
                .context("no memory for the picture")?;
            let mut exported = vk::ExportMemoryAllocateInfo::default()
                .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(self.image);
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(needed.size)
                .memory_type_index(kind)
                .push_next(&mut exported)
                .push_next(&mut dedicated);
            self.memory = device.raw.allocate_memory(&info, None)?;
            device.raw.bind_image_memory(self.image, self.memory, 0)?;
            let files = khr::external_memory_fd::Device::new(&device.instance.raw, &device.raw);
            let info = vk::MemoryGetFdInfoKHR::default()
                .memory(self.memory)
                .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
            Ok((needed.size, files.get_memory_fd(&info)?))
        }
    }

    /// Makes a texture of the `allocated` bytes of memory behind `file`, which the host's
    /// context closes.
    fn import(&mut self, allocated: u64, file: i32) -> anyhow::Result<()> {
        let gl = &self.gl;
        let (width, height) = (i32::try_from(self.size.0)?, i32::try_from(self.size.1)?);
        // SAFETY: the host's context is current, and the texture is described as the image is.
        unsafe {
            (gl.create_memory)(1, &mut self.memory_object);
            (gl.set_memory_parameter)(self.memory_object, DEDICATED_MEMORY_OBJECT, &1);
            (gl.import_memory)(self.memory_object, allocated, HANDLE_TYPE_OPAQUE_FD, file);
            let texture = gl.raw.create_texture().map_err(anyhow::Error::msg)?;
            self.texture = Some(texture);
            gl.raw.bind_texture(glow::TEXTURE_2D, Some(texture));
            (gl.store_texture)(
                glow::TEXTURE_2D,
                1,
                glow::RGBA8,
                width,
                height,
                self.memory_object,
                0,
            );
            gl.raw.bind_texture(glow::TEXTURE_2D, None);
        }
        gl.check("OpenGL ES refused the memory of the picture")
    }

    pub fn image(&self) -> vk::Image {
        self.image
    }

    pub fn texture(&self) -> NonZeroU32 {
        // `new` returns no picture without its texture.
        self.texture.map_or(NonZeroU32::MIN, |texture| texture.0)
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

impl Drop for SharedPicture {
    fn drop(&mut self) {
        let (gl, device) = (&self.gl, &self.device.raw);
        // SAFETY: the host's context is current and ends its reads; the device has ended the
        // copies. Nothing uses the objects, and deleting a null one does nothing.
        unsafe {
            gl.raw.finish();
            if let Some(texture) = self.texture {
                gl.raw.delete_texture(texture);
            }
            (gl.delete_memory)(1, &self.memory_object);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

/// Checks that the GPU can share an image of `size` pixels.
fn ensure_shareable(device: &Device, size: (u32, u32)) -> anyhow::Result<()> {
    let mut asked = vk::PhysicalDeviceExternalImageFormatInfo::default()
        .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
    let asked = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(FORMAT)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(TILING)
        .usage(USAGE)
        .push_next(&mut asked);
    let mut shared = vk::ExternalImageFormatProperties::default();
    let mut possible = vk::ImageFormatProperties2::default().push_next(&mut shared);
    // SAFETY: the instance is alive and has the version of this query, and the GPU is one of
    // its devices.
    unsafe {
        device
            .instance
            .raw
            .get_physical_device_image_format_properties2(device.gpu, &asked, &mut possible)
    }
    .context("the GPU cannot share a picture")?;
    let largest = possible.image_format_properties.max_extent;
    ensure!(
        size.0 <= largest.width && size.1 <= largest.height,
        "the GPU cannot share a picture of {size:?} pixels"
    );
    ensure!(
        shared
            .external_memory_properties
            .external_memory_features
            .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE),
        "the GPU cannot share a picture with another API"
    );
    Ok(())
}
