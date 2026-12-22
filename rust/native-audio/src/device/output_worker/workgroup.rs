//! Resolve CPAL's opened Core Audio device by its UID. These HAL queries and
//! CF objects belong to output preparation/route changes, never the callback.
use crate::device::hal::{self, Property};
use crate::render::{AudioWorkgroup, Renderer, TrackWorkgroupControl};
use std::ffi::c_void;

fn device_group(device: &cpal::Device) -> Option<AudioWorkgroup> {
    let id = hal::device_id(device)?;
    // The HAL returns a separate owning OS object for oswg, released
    // through AudioWorkgroup.
    let group = unsafe { hal::read(id, &Property::global(b"oswg"), std::ptr::null_mut::<c_void>()) }?;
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
