//! What a core hands over through the functions of its interface, from any of its threads.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use ash::vk;

use crate::libretro::vulkan::Image;

/// The frames that the core and the GPU may work on at once.
pub const FRAMES: usize = 2;

/// An image that the core drew.
#[derive(Clone, Copy)]
pub struct Picture {
    pub image: vk::Image,
    pub layout: vk::ImageLayout,
    pub format: vk::Format,
    pub range: vk::ImageSubresourceRange,
    /// The family of the queue that owns it.
    pub family: u32,
}

/// What the core handed over for its next frame.
#[derive(Default)]
pub struct Handed {
    pub picture: Option<Picture>,
    /// Those that the use of the picture waits for.
    pub semaphores: Vec<vk::Semaphore>,
    /// The commands that draw the picture, when the core leaves it to the host to submit them.
    pub commands: Vec<vk::CommandBuffer>,
    /// The one that tells the core that the host has read the picture, if it is not null.
    pub signal: vk::Semaphore,
}

/// The lock of the queue, taken and released by separate calls of the core.
#[derive(Default)]
pub struct QueueLock {
    taken: Mutex<bool>,
    released: Condvar,
}

impl QueueLock {
    fn lock(&self) {
        let taken = lock(&self.taken);
        let free = self.released.wait_while(taken, |taken| *taken);
        *free.unwrap_or_else(PoisonError::into_inner) = true;
    }

    fn unlock(&self) {
        *lock(&self.taken) = false;
        self.released.notify_one();
    }

    /// Runs `f`, which does not panic, while no thread of the core uses the queue.
    pub fn locked<R>(&self, f: impl FnOnce() -> R) -> R {
        self.lock();
        let result = f();
        self.unlock();
        result
    }
}

#[derive(Default)]
pub struct Exchange {
    pub queue: QueueLock,
    index: AtomicU32,
    handed: Mutex<Handed>,
}

impl Exchange {
    /// Starts the frame of `index`, whose last work has ended.
    pub fn set_index(&self, index: usize) {
        self.index.store(index as u32, Ordering::Release);
    }

    pub fn take(&self) -> Handed {
        std::mem::take(&mut *lock(&self.handed))
    }

    /// Takes what comes with a frame that repeats the last one. A picture and its semaphores
    /// wait for the next frame that is not.
    pub fn take_repeated(&self) -> Handed {
        let mut handed = lock(&self.handed);
        Handed {
            commands: std::mem::take(&mut handed.commands),
            signal: std::mem::take(&mut handed.signal),
            ..Handed::default()
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The exchange of a `handle` of the interface.
///
/// # Safety
/// The handle is the one given in the interface, which lives until the core has released its
/// context.
unsafe fn exchange<'a>(handle: *mut c_void) -> &'a Exchange {
    // SAFETY: guaranteed by the caller; an exchange is only ever shared.
    unsafe { &*handle.cast::<Exchange>() }
}

/// The `count` values at `values`, which a core may leave null when there are none.
///
/// # Safety
/// `values` is null or an array of `count` values.
unsafe fn array<T: Copy>(values: *const T, count: u32) -> Vec<T> {
    if values.is_null() {
        return Vec::new();
    }
    // SAFETY: guaranteed by the caller.
    unsafe { std::slice::from_raw_parts(values, count as usize) }.to_vec()
}

pub unsafe extern "C" fn set_image(
    handle: *mut c_void,
    image: *const Image,
    num_semaphores: u32,
    semaphores: *const vk::Semaphore,
    src_queue_family: u32,
) {
    // SAFETY: libretro defines the handle, and the image and the semaphores as valid in the
    // call.
    let (exchange, image, semaphores) = unsafe {
        (
            exchange(handle),
            image.as_ref(),
            array(semaphores, num_semaphores),
        )
    };
    let mut handed = lock(&exchange.handed);
    handed.picture = image.map(|image| Picture {
        image: image.create_info.image,
        layout: image.image_layout,
        format: image.create_info.format,
        range: image.create_info.subresource_range,
        family: src_queue_family,
    });
    handed.semaphores = semaphores;
}

pub unsafe extern "C" fn set_command_buffers(
    handle: *mut c_void,
    num_cmd: u32,
    cmd: *const vk::CommandBuffer,
) {
    // SAFETY: libretro defines the handle, and the array as valid in the call.
    let (exchange, commands) = unsafe { (exchange(handle), array(cmd, num_cmd)) };
    lock(&exchange.handed).commands = commands;
}

pub unsafe extern "C" fn set_signal_semaphore(handle: *mut c_void, semaphore: vk::Semaphore) {
    // SAFETY: libretro defines the handle.
    let exchange = unsafe { exchange(handle) };
    lock(&exchange.handed).signal = semaphore;
}

pub unsafe extern "C" fn sync_index(handle: *mut c_void) -> u32 {
    // SAFETY: libretro defines the handle.
    unsafe { exchange(handle) }.index.load(Ordering::Acquire)
}

pub unsafe extern "C" fn sync_index_mask(_handle: *mut c_void) -> u32 {
    (1 << FRAMES) - 1
}

/// There is nothing to wait for: a frame starts once the last work of its index has ended.
pub unsafe extern "C" fn wait_sync_index(_handle: *mut c_void) {}

pub unsafe extern "C" fn lock_queue(handle: *mut c_void) {
    // SAFETY: libretro defines the handle.
    unsafe { exchange(handle) }.queue.lock();
}

pub unsafe extern "C" fn unlock_queue(handle: *mut c_void) {
    // SAFETY: libretro defines the handle.
    unsafe { exchange(handle) }.queue.unlock();
}
