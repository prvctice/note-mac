//! The few Core Audio HAL reads CPAL does not offer, on a device it opened
//! (found by its UID). Ordinary threads only, never the callback.
use cpal::traits::DeviceTrait;
use std::ffi::c_void;

#[repr(C)]
pub(super) struct Property {
    selector: u32,
    scope: u32,
    element: u32,
}
impl Property {
    pub(super) fn global(selector: &[u8; 4]) -> Self {
        Self::scoped(selector, b"glob")
    }
    pub(super) fn scoped(selector: &[u8; 4], scope: &[u8; 4]) -> Self {
        Self {
            selector: u32::from_be_bytes(*selector),
            scope: u32::from_be_bytes(*scope),
            element: 0,
        }
    }
}
#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        id: u32,
        address: *const Property,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

/// The AudioObjectID of an opened CPAL device.
pub(super) fn device_id(device: &cpal::Device) -> Option<u32> {
    let uid = device.id().ok()?;
    let text = uid.id();
    // Core Foundation owns this +1 temporary.
    let key = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len().try_into().ok()?,
            0x08000100,
            0,
        )
    };
    if key.is_null() {
        return None;
    }
    let mut id = 0u32;
    let mut size = size_of_val(&id) as u32;
    let found = unsafe {
        AudioObjectGetPropertyData(
            1,
            &Property::global(b"uidd"),
            size_of_val(&key) as u32,
            std::ptr::from_ref(&key).cast(),
            &mut size,
            std::ptr::from_mut(&mut id).cast(),
        )
    };
    unsafe {
        CFRelease(key);
    }
    (found == 0 && id != 0).then_some(id)
}

/// One property of object `id` as a `T`; `None` when it has none.
///
/// # Safety
/// `T` must be the property's own C type (or a longer one it may fill part
/// of: a list's first elements), for which every bit pattern is valid.
pub(super) unsafe fn read<T>(id: u32, address: &Property, empty: T) -> Option<T> {
    let mut value = empty;
    let mut size = size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            id,
            address,
            0,
            std::ptr::null(),
            &mut size,
            std::ptr::from_mut(&mut value).cast(),
        )
    };
    (status == 0 && size != 0).then_some(value)
}
