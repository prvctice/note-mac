//! Resolve CPAL's opened Core Audio device by its UID. These HAL queries and
//! CF objects belong to output preparation/route changes, never the callback.
use crate::render::{AudioWorkgroup, Renderer, TrackWorkgroupControl};
use cpal::traits::DeviceTrait;
use std::ffi::c_void;

#[repr(C)]
struct Property {
    selector: u32,
    scope: u32,
    element: u32,
}
impl Property {
    fn global(selector: &[u8; 4]) -> Self {
        Self {
            selector: u32::from_be_bytes(*selector),
            scope: u32::from_be_bytes(*b"glob"),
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

fn device_group(device: &cpal::Device) -> Option<AudioWorkgroup> {
    let uid = device.id().ok()?;
    let text = uid.id();
    // Core Foundation owns this +1 temporary. The HAL returns a separate
    // owning OS object for oswg, released through AudioWorkgroup.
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
    if found != 0 || id == 0 {
        return None;
    }
    let mut group = std::ptr::null_mut::<c_void>();
    let mut size = size_of_val(&group) as u32;
    let read = unsafe {
        AudioObjectGetPropertyData(
            id,
            &Property::global(b"oswg"),
            0,
            std::ptr::null(),
            &mut size,
            std::ptr::from_mut(&mut group).cast(),
        )
    };
    if read != 0 {
        return None;
    }
    unsafe { AudioWorkgroup::from_owned(group) }
}

#[derive(Default)]
pub(super) struct Binding {
    group: Option<AudioWorkgroup>,
    helpers: Option<TrackWorkgroupControl>,
}
impl Binding {
    pub(super) fn for_device(device: &cpal::Device) -> Self {
        Self {
            group: device_group(device),
            helpers: None,
        }
    }
    pub(super) fn attach(&mut self, renderer: &Renderer) {
        self.helpers = renderer.track_workgroup_control();
        if let Some(helpers) = &self.helpers {
            helpers.bind(self.group.as_ref());
        }
    }
    pub(super) fn detach(&mut self) {
        self.helpers = None;
    }
    pub(super) fn changed(&mut self, selected: Option<&str>) {
        use cpal::traits::HostTrait;
        let Some(helpers) = &self.helpers else {
            return;
        };
        let host = cpal::default_host();
        let device = match selected {
            Some(id) => id.parse().ok().and_then(|id| host.device_by_id(&id)),
            None => host.default_output_device(),
        };
        let group = device.as_ref().and_then(device_group);
        helpers.bind(group.as_ref());
        self.group = group;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::traits::HostTrait;
    #[test]
    #[ignore = "requires a multi-core Mac with a Core Audio output device"]
    fn helpers_join_leave_and_rejoin_the_actual_output_workgroup() {
        let device = cpal::default_host()
            .default_output_device()
            .expect("output device");
        let group = device_group(&device).expect("HAL IO thread workgroup");
        let (mut renderer, _port) = Renderer::new(48_000).unwrap();
        renderer.enable_track_workers();
        let controls = renderer.track_workgroup_control().expect("track workers");
        let joined = controls.bind(Some(&group));
        eprintln!("{} · {} helpers joined", device, joined);
        assert!(joined > 0);
        assert_eq!(controls.joined_count(), joined);
        assert_eq!(controls.bind(None), 0);
        assert_eq!(controls.joined_count(), 0);
        assert_eq!(controls.bind(Some(&group)), joined);
        drop(renderer);
        assert_eq!(controls.joined_count(), 0);
    }
}
