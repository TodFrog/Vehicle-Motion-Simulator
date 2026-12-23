//! Windows multimedia joystick API, declared by hand from the documented
//! signatures and layouts. Only three query functions are imported.
//!
//! Sources (Microsoft Learn, Win32 API reference, joystickapi.h):
//! - <https://learn.microsoft.com/windows/win32/api/joystickapi/nf-joystickapi-joygetnumdevs>
//! - <https://learn.microsoft.com/windows/win32/api/joystickapi/nf-joystickapi-joygetdevcapsw>
//! - <https://learn.microsoft.com/windows/win32/api/joystickapi/nf-joystickapi-joygetposex>
//! - <https://learn.microsoft.com/windows/win32/api/joystickapi/ns-joystickapi-joycapsw>
//! - <https://learn.microsoft.com/windows/win32/api/joystickapi/ns-joystickapi-joyinfoex>
#![allow(unsafe_code)]
use crate::{AXES, Axes, Backend, DeviceInfo, DeviceKey};
use std::collections::BTreeMap;

const JOYERR_NOERROR: u32 = 0;
/// X, Y, Z, R, U, V, POV and buttons.
const JOY_RETURNALL: u32 = 0xff;
/// Capability bits of Z, R, U and V. X and Y always exist.
const HAS_AXIS: [u32; AXES] = [0, 0, 1, 2, 4, 8];

#[repr(C)]
#[derive(Clone, Copy)]
struct JoyCapsW {
    mid: u16,
    pid: u16,
    name: [u16; 32],
    x: [u32; 2],
    y: [u32; 2],
    z: [u32; 2],
    num_buttons: u32,
    period: [u32; 2],
    r: [u32; 2],
    u: [u32; 2],
    v: [u32; 2],
    caps: u32,
    max_axes: u32,
    num_axes: u32,
    max_buttons: u32,
    reg_key: [u16; 32],
    oem_vxd: [u16; 260],
}
const _: () = assert!(size_of::<JoyCapsW>() == 728);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct JoyInfoEx {
    size: u32,
    flags: u32,
    axes: [u32; AXES],
    buttons: u32,
    button_number: u32,
    pov: u32,
    reserved: [u32; 2],
}
const _: () = assert!(size_of::<JoyInfoEx>() == 52);

#[link(name = "winmm")]
unsafe extern "system" {
    fn joyGetNumDevs() -> u32;
    fn joyGetDevCapsW(id: usize, caps: *mut JoyCapsW, size: u32) -> u32;
    fn joyGetPosEx(id: u32, info: *mut JoyInfoEx) -> u32;
}

fn caps(slot: u32) -> Option<JoyCapsW> {
    // SAFETY: every field is an integer, for which all zero bits are valid.
    let mut caps: JoyCapsW = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer is to a live, writable structure of the given size.
    let code = unsafe { joyGetDevCapsW(slot as usize, &mut caps, size_of::<JoyCapsW>() as u32) };
    (code == JOYERR_NOERROR).then_some(caps)
}

fn position(slot: u32) -> Option<[u32; AXES]> {
    let mut info = JoyInfoEx {
        size: size_of::<JoyInfoEx>() as u32,
        flags: JOY_RETURNALL,
        ..JoyInfoEx::default()
    };
    // SAFETY: the pointer is to a live, writable structure with its size set.
    let code = unsafe { joyGetPosEx(slot, &mut info) };
    (code == JOYERR_NOERROR).then_some(info.axes)
}

type Ranges = [Option<[u32; 2]>; AXES];

fn ranges(c: &JoyCapsW) -> Ranges {
    let all = [c.x, c.y, c.z, c.r, c.u, c.v];
    std::array::from_fn(|i| {
        let present = HAS_AXIS[i] == 0 || c.caps & HAS_AXIS[i] != 0;
        (present && all[i][1] > all[i][0]).then_some(all[i])
    })
}

fn scale(raw: [u32; AXES], ranges: &Ranges) -> Axes {
    std::array::from_fn(|i| {
        ranges[i].map(|[low, high]| {
            ((f64::from(raw[i]) - f64::from(low)) / (f64::from(high) - f64::from(low)))
                .clamp(0., 1.)
        })
    })
}

#[derive(Default)]
pub struct WinMm {
    ranges: BTreeMap<u32, Ranges>,
}
impl Backend for WinMm {
    fn scan(&mut self) -> Vec<DeviceInfo> {
        self.ranges.clear();
        // SAFETY: takes no arguments and only returns a count.
        let slots = unsafe { joyGetNumDevs() };
        let mut found = Vec::new();
        for slot in 0..slots {
            // Slots exist without hardware, so only a successful read counts.
            if position(slot).is_none() {
                continue;
            }
            let Some(c) = caps(slot) else { continue };
            let ranges = ranges(&c);
            self.ranges.insert(slot, ranges);
            let end = c.name.iter().position(|&u| u == 0).unwrap_or(c.name.len());
            found.push(DeviceInfo {
                slot,
                key: DeviceKey {
                    vendor: c.mid,
                    product: c.pid,
                },
                name: String::from_utf16_lossy(&c.name[..end]),
                axes: ranges.map(|r| r.is_some()),
                buttons: c.num_buttons,
                synthetic: false,
            });
        }
        found
    }

    fn read(&mut self, slot: u32) -> Option<Axes> {
        let ranges = self.ranges.get(&slot)?;
        position(slot).map(|raw| scale(raw, ranges))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_to_the_reported_range_and_drops_missing_axes() {
        let mut ranges: Ranges = [None; AXES];
        ranges[0] = Some([0, 65_535]);
        ranges[1] = Some([100, 300]);
        let axes = scale([65_535, 150, 7, 0, 0, 0], &ranges);
        assert_eq!(axes, [Some(1.), Some(0.25), None, None, None, None]);
        assert_eq!(scale([0, 999, 0, 0, 0, 0], &ranges)[1], Some(1.));
    }

    #[test]
    fn searching_this_computer_is_safe_with_or_without_a_device() {
        let mut api = WinMm::default();
        for device in api.scan() {
            assert!(!device.synthetic);
            assert!(device.axes[0] || device.axes[1] || device.buttons > 0);
        }
        assert_eq!(api.read(9_999), None);
    }
}
