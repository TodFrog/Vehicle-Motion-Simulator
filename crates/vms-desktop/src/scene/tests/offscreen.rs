//! Draws pictures without a window.
use super::*;

/// Waits for the graphics driver without another dependency.
pub fn wait<T>(work: impl Future<Output = T>) -> T {
    let mut work = std::pin::pin!(work);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        match work.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

/// One instance for the life of the process, for the reason given in `adapter.rs` of `vms-gpu`: the
/// NVIDIA driver can crash when the last one goes away.
static INSTANCE: std::sync::LazyLock<wgpu::Instance> =
    std::sync::LazyLock::new(wgpu::Instance::default);

pub fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let adapter = wait(INSTANCE.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    eprintln!("{}", adapter.get_info().name);
    wait(adapter.request_device(&Default::default(), None)).ok()
}

/// Draws one moment without a window and returns its pixels.
pub fn picture(
    gpu: &(wgpu::Device, wgpu::Queue),
    renderer: &mut gpu::Renderer,
    scene: &Scene,
    case: &Case,
    sample: &Sample,
    [w, h]: [u32; 2],
) -> Vec<u8> {
    let (device, queue) = gpu;
    renderer.set_road(device, scene.road.as_ref());
    renderer.set_trail(device, scene.trail.as_ref().unwrap());
    upload(renderer, device, scene.map.as_ref());
    renderer.resize(device, [w, h]);
    let v = scene.pose(case, sample);
    let now = scene.moment(case, sample, &v, w as f32 / h as f32);
    draw(renderer, device, queue, case, &now, scene.road.as_ref());
    let row = (w * 4).next_multiple_of(256);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        renderer.output().unwrap().0.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    let _ = device.poll(wgpu::Maintain::Wait);
    let data = buffer.slice(..).get_mapped_range();
    data.chunks(row as usize)
        .flat_map(|line| line[..(w * 4) as usize].iter().copied())
        .collect()
}

/// Writes a new file.
pub fn save(path: &std::path::Path, [w, h]: [u32; 2], pixels: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create_new(path);
    let file = file.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let file = std::io::BufWriter::new(file);
    let mut png = png::Encoder::new(file, w, h);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    let mut out = png.write_header().unwrap();
    out.write_image_data(pixels).unwrap();
}

/// Size and pixels of a file made by `save`.
pub fn read(path: &std::path::Path) -> ([u32; 2], Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    ([info.width, info.height], pixels)
}

/// Draws the edges of the given box over a picture, to compare them with the vehicle.
pub fn trace_box(pixels: &mut [u8], [w, h]: [u32; 2], frame: &Frame, actor: &Actor) {
    let half = actor.size_m.map(|v| 0.5 * v as f32);
    let place = glam::Mat4::from_translation(Vec3::from(actor.position_m.map(|v| v as f32)))
        * glam::Mat4::from_rotation_z(actor.yaw_rad as f32);
    let corner = |k: usize| {
        let sign = |bit: usize| if k >> bit & 1 == 1 { 1.0 } else { -1.0 };
        let p = vec3(
            sign(0) * half[0],
            sign(1) * half[1],
            (sign(2) + 1.0) * half[2],
        );
        frame.view_proj * place * p.extend(1.0)
    };
    for k in 0..8 {
        for bit in (0..3).filter(|bit| k >> bit & 1 == 0) {
            let (a, b) = (corner(k), corner(k | 1 << bit));
            for step in 0..=2000 {
                let p = a.lerp(b, step as f32 / 2000.0);
                let x = (0.5 + 0.5 * p.x / p.w) * w as f32;
                let y = (0.5 - 0.5 * p.y / p.w) * h as f32;
                if p.w > 0.0 && x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32 {
                    let at = ((y as u32 * w + x as u32) * 4) as usize;
                    pixels[at..at + 3].copy_from_slice(&[255, 0, 200]);
                }
            }
        }
    }
}

/// Mean of red, green and blue over a part of the picture given in fractions.
pub fn mean(pixels: &[u8], [w, h]: [u32; 2], x: [f32; 2], y: [f32; 2]) -> [f32; 3] {
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for r in (y[0] * h as f32) as u32..(y[1] * h as f32) as u32 {
        for c in (x[0] * w as f32) as u32..(x[1] * w as f32) as u32 {
            let at = ((r * w + c) * 4) as usize;
            (0..3).for_each(|k| sum[k] += f32::from(pixels[at + k]));
            count += 1.0;
        }
    }
    sum.map(|v| v / count)
}
