//! Checks of `quarter.wgsl` against the Rust side that need no GPU.
use super::{Interval, Packet, Record};
use std::mem::offset_of;
use vms_gpu::WORKGROUP;
use wgpu::naga::{
    Module, TypeInner,
    front::wgsl,
    valid::{Capabilities, ValidationFlags, Validator},
};

/// Size of a WGSL struct with the name and offset of each member.
fn layout<'a>(module: &'a Module, name: &str) -> (usize, Vec<(&'a str, usize)>) {
    let mut types = module.types.iter().map(|(_, t)| t);
    let found = types.find(|t| t.name.as_deref() == Some(name));
    let Some(TypeInner::Struct { members, span }) = found.map(|t| &t.inner) else {
        panic!("no struct {name}");
    };
    let members = members
        .iter()
        .map(|m| (m.name.as_deref().unwrap(), m.offset as usize));
    (*span as usize, members.collect())
}

#[test]
fn shader_is_valid_and_matches_the_rust_layouts() {
    let module = wgsl::parse_str(include_str!("../quarter.wgsl")).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    let [main] = &module.entry_points[..] else {
        panic!("one entry point expected");
    };
    assert_eq!(main.name, "main");
    assert_eq!(main.workgroup_size, [WORKGROUP, 1, 1]);
    // The layout comes from the shader, so an unused binding would make the
    // bind group of the tile invalid.
    let used = module
        .global_variables
        .iter()
        .filter(|(handle, _)| !info.get_entry_point(0)[*handle].is_empty())
        .map(|(_, v)| v.binding.as_ref().map(|b| (b.group, b.binding)).unwrap());
    assert!(used.eq((0..3).map(|binding| (0, binding))));

    macro_rules! same {
        ($name:ident: $($field:ident)+) => {
            assert_eq!(
                layout(&module, stringify!($name)),
                (
                    size_of::<$name>(),
                    vec![$((stringify!($field), offset_of!($name, $field))),+],
                )
            );
        };
    }
    same!(Packet: suspension tire start_whole start_part rate pad);
    same!(Record: state metrics completed failed pad);
    same!(Interval: count start end dt half_dt sixth_dt pad);
}
