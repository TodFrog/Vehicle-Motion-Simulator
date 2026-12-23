//! Times on the graphics card of this PC.
use super::{offscreen::*, *};

#[test]
#[ignore = "measures the graphics card"]
fn time_pictures() {
    let (device, queue) = device().unwrap();
    let mut renderer = gpu::Renderer::new(&device);
    let size = [1500, 900];
    let run = |renderer: &mut gpu::Renderer, scene: &Scene, case: &Case, s: &Sample| {
        let mut times: Vec<f64> = (0..240)
            .map(|_| {
                let start = std::time::Instant::now();
                let v = scene.pose(case, s);
                let now = scene.moment(case, s, &v, 1500.0 / 900.0);
                draw(renderer, &device, &queue, case, &now, None);
                let _ = device.poll(wgpu::Maintain::Wait);
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        times.drain(..40);
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    for round in 0..3 {
        for mu in [0.95, 0.6, 0.3, 0.15] {
            let case = with_mu(Case::default(), mu);
            let (mut scene, samples) = ready(&case);
            let s = &samples[samples.len() / 2];
            scene.set_view(View::Chase);
            renderer.set_trail(&device, scene.trail.as_ref().unwrap());
            renderer.resize(&device, size);
            let alone = run(&mut renderer, &scene, &case, s);
            let four = [12.0, 24.0, 36.0, 48.0];
            scene.set_actors(&four.map(|x| lead(&case, s, VehicleKind::Suv, x, 0.0)));
            let all = run(&mut renderer, &scene, &case, s);
            eprintln!("round {round} mu {mu}: {alone:.2} ms, with 4 vehicles {all:.2} ms");
        }
    }
}

/// The largest map the format allows, compared with no map at all.
#[test]
#[ignore = "measures the graphics card"]
fn time_maps() {
    let (device, queue) = device().unwrap();
    let mut renderer = gpu::Renderer::new(&device);
    renderer.resize(&device, [1500, 900]);
    let case = Case::default();
    let (mut scene, samples) = ready(&case);
    renderer.set_trail(&device, scene.trail.as_ref().unwrap());
    for (name, map) in [
        ("none", None),
        ("town", Some(town())),
        ("largest", Some(map::tests::largest())),
    ] {
        let start = std::time::Instant::now();
        scene.set_map(map.as_ref());
        let copied = start.elapsed();
        upload(&mut renderer, &device, scene.map.as_ref());
        let built = start.elapsed() - copied;
        let start = std::time::Instant::now();
        scene.set_map(map.as_ref());
        let same = start.elapsed();
        for (view, distance) in [(View::Chase, 7.6), (View::Top, 200.0)] {
            scene.set_view(view);
            scene.camera.distance = distance;
            let mut times: Vec<[f64; 2]> = (0..140)
                .map(|_| {
                    let start = std::time::Instant::now();
                    let ms = |s: std::time::Instant| s.elapsed().as_secs_f64() * 1e3;
                    let v = scene.pose(&case, &samples[0]);
                    let now = scene.moment(&case, &samples[0], &v, 1500.0 / 900.0);
                    draw(&mut renderer, &device, &queue, &case, &now, None);
                    let cpu = ms(start);
                    let _ = device.poll(wgpu::Maintain::Wait);
                    [cpu, ms(start)]
                })
                .skip(40)
                .collect();
            let mut middle = |k: usize| {
                times.sort_by(|a, b| a[k].total_cmp(&b[k]));
                times[times.len() / 2][k]
            };
            eprintln!(
                "{name} {view:?}: processor {:.2} ms, picture {:.2} ms; validated {copied:?}, built {built:?}, unchanged {same:?}",
                middle(0),
                middle(1)
            );
        }
    }
}
