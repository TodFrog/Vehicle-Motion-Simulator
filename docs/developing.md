# Developer guide

VMS 0.6.0 | [Build from source](../README.md#build-from-source) / [Model](../crates/vms-vehicle/MODEL.md) / [Validation](validation.md)

This guide is for a person or a coding assistant who changes the source for the first time. It needs a checkout of the repository. Start with the map, read the rules, then follow the recipe for the thing you want to add. The first lines of each source file say what the file is for.

In a recipe, a file name is relative to the `src` folder of the crate named before it. `tools/check_docs.py` fails when a file or a name in this guide no longer exists.

## Map

### Crates

| Crate | What it is for | Uses |
|---|---|---|
| `vms-engine` | Quarter-car equations | nothing |
| `vms-vehicle` | 14-DOF car: parameters, catalog of vehicles, tires, suspension, solvers | nothing |
| `vms-exchange` | Reads tables from other tools | nothing |
| `vms-wheel` | Reads a steering wheel and pedals, never writes to them | nothing |
| `vms-gpu` | Full-car kernel in WGSL, choice of the adapter, limits of a command | vehicle |
| `vms-compute` | Batches on CPU or GPU, comparison of both, quarter-car kernel | engine, vehicle, gpu |
| `vms-runner` | Cases, scenarios, model versions, stored runs, sweeps | engine, vehicle, exchange, compute |
| `vms-lab` | Experiments: traffic, sensors, controllers, maps, sessions | vehicle, runner |
| `vms-cli` | `vms.exe` | vehicle, compute, runner, lab |
| `vms-desktop` | `VMS-Desktop.exe` | vehicle, compute, runner, lab, wheel |
| `vms-simulink` | Static library for the MEX file | vehicle, runner without its `batch` feature |
| `vms-fmi2` | Quarter-car FMU | engine |

"Nothing" means no other crate of the workspace. What the CLI and the desktop both need belongs in a library.

### Folders of vms-desktop

| Place | Job |
|---|---|
| `main.rs`, `args.rs`, `native.rs` | Command line, window, `--capture` |
| `app.rs`, `app/` | The state `Workbench` and the frame around everything. `app/jobs.rs` starts jobs, `app/draft.rs` replaces the input |
| `pages.rs`, `pages/` | Settings, one file per page |
| `results.rs`, `results/` | Results below the picture, one file per tab |
| `pickers/`, `garage/`, `map_editor/`, `world_editor/`, `wheel/` | Windows and larger editors |
| `scene.rs`, `scene/` | 3D view: camera, meshes, weather, shaders, GPU buffers |
| `vehicle.rs`, `vehicle/` | Drawn shape and name of each vehicle |
| `work.rs`, `work/` | The jobs themselves, away from the frame loop. File dialogs are in `work/dialogs.rs` only |
| `workspace/` | State without drawing: settings file, paths, edits of each test, Korean messages |
| `ui/` | Theme, icons, widgets, plots, shared names |
| `testkit/`, `tests/`, `fixtures/` | Test helpers, tests of whole flows, files that earlier versions saved |

## Rules

1. **One job per file.** A module is `name.rs` plus the folder `name/`, never `name/mod.rs`.
2. **One table per kind.** Vehicles, obstacles, sensors, commands, pages, results, views, signals and scenarios each have one table. Names, lists, buttons and command-line values come from it.
3. **Let the compiler ask.** Use an exhaustive `match` on an enum, not a comparison of strings and not `_ =>`. Take a structure apart without `..` where every field matters. A new kind or field then does not compile until each place has an answer.
4. **Libraries never depend on the CLI or the desktop.**
5. **Private by default**, then `pub(crate)`. `pub` is for the real interface of a crate.
6. **Only `app/` starts jobs** in the desktop. A page edits the draft. It edits the experiment through `Workbench::change_lab`, so that the result, the check of the input and the preview follow.
7. **Everything stored is a format**: identifiers, field names and their order, warning texts, exit codes. An older file must open, and an older version must refuse a newer file instead of misreading it.
8. **Numbers stay bit-identical** unless the commit is a named correction. Reproduce a bug with a failing test first.
9. Never weaken or ignore a test to get a change through. Move and change code in separate commits.

## Recipes

"Reports" says what stops you when a step is missing. "By hand" is what nothing reports.

### Vehicle

1. `vms-vehicle`: `catalog/vehicles.rs`. For a class, a line in `VehicleKind` and its `Class` record. For a real car, a line in `Variant` and its `Reference` record with the source of each figure. Raise `VERSION` in `catalog.rs`, also when no other vehicle changes.
2. `vms-desktop`: a file in `vehicle/`, its `mod` line and its arm in `Vehicle::of` or `Vehicle::reference`. For a real car also `reference_in_hint` in `ui/names.rs`.
3. `vms-cli`: `vehicle_text` or `reference_text` in `commands/catalog.rs`.
4. The identifier in the schemas in `examples/full`.
5. For a class, `KINDS` in `tools/python/vmslink/traffic.py` and `CLASSES` in `tools/package_windows.py`.
6. The benchmark records of this version that list the classes or `VERSION`: `aero`, `driving` and `reference` in `docs/benchmarks`. [advanced.md](advanced.md) has the commands. `VMS_REFERENCE_REPORT` works like `VMS_DRIVING_REPORT`. The rows of the other vehicles must not change, apart from times.

Reports: the compiler for steps 2 and 3 and for the expected values in `tests/catalog.rs` and `program_gpu.rs`. `the_schemas_say_the_same_as_the_code` for step 4, `the_python_package_writes_what_can_be_read` for `KINDS`, `the_catalog_has_a_new_version_when_its_numbers_change` for the version, `package_windows.py` for `CLASSES` and step 6. The fingerprint keeps the first classes in their old records and puts a new one in records of its own.

By hand: look at the new body beside the others in the pictures of `save_kinds` and `save_cards`, and at the picker and the garage in the smallest window. The recommended car in `garage.rs`. The picture `docs/preview/vehicles.png` is `picker-1500` of `save_cards`. Search the manuals for the number of classes and for `minivan`, above all [catalog-cli.md](catalog-cli.md), [CATALOG.md](../crates/vms-vehicle/CATALOG.md), [garage.md](garage.md) and [vehicle-rights.md](vehicle-rights.md).

### Tire model

1. `vms-vehicle`: a file in `tire/`, a variant of `Model` in `tire.rs` with its arms, and the choice in `Params::tire_model`.
2. Its coefficients are a new optional field of `Params`. Follow the next recipe for it.
3. `vms-gpu`: `Features::for_cases` in `full.rs` and `Packet::new` in `full/packet.rs`. Return `None` there as long as the shader has no kernel. Batches are then refused with "GPU has no kernel for the tire model".
4. `vms-runner`: `full/scenarios/setup.rs` needs the peak friction and the cornering stiffness.

Reports: the compiler for every `match`. By hand: a page for the coefficients in `pages/vehicle.rs` of the desktop, a check against an independent calculation as in `tools/check_slip.py`, [ADVANCED.md](../crates/vms-vehicle/ADVANCED.md).

### Optional input or model version

An input that old files do not have is always an `Option`:

```rust
#[serde(default, deserialize_with = "provided", skip_serializing_if = "Option::is_none")]
pub wind: Option<Wind>,
```

Do not add a plain field to `Params`, `Tire` or `Suspension`, not even with `#[serde(default)]`. In a trial with one more suspension coefficient, 39 tests failed: stored cases were refused, and hashes, schemas and the catalog changed.

1. `vms-vehicle`: the field, its limits in `check_ranges!`, its default, and `catalog/edits.rs`.
2. `vms-gpu`: `Packet::new` in `full/packet.rs`.
3. `vms-runner`: `full/models.rs`. Append a `Model` to `ALL`, a constant, and the input in `inputs`. A new version of the application also goes into `RELEASES`.
4. Schema and example in `examples/full`, both in `EXAMPLES` of `tools/package_windows.py`. Use the field in `crates/vms-runner/tests/schemas/inputs.rs`.
5. `vms-desktop`: the page that edits it. The comparison of two runs counts a field of `Params` by itself. Any other field needs `results/compare/relation.rs`, and one of `Case` also `basis` in `app/draft.rs`.

Reports: the compiler for all of these except the schemas, the examples and the page. `the_schemas_say_the_same_as_the_code` and `every_version_ships_its_schema_and_an_example` for step 4, `this_version_reads_its_own_runs` for a forgotten release.

By hand: the page, `MODELS` in `tools/compare_cli.py`, `simulink/verify_vms.m`, [PORTS.md](../simulink/PORTS.md), [MODEL.md](../crates/vms-vehicle/MODEL.md).

### GPU parameter

1. `vms-gpu`: a slot in `Packet` in `full/packet.rs`. Coefficients per axle go into `pairs!`. For a new row, raise the length of the array and the row numbers.
2. The same member at the same place of `Packet` in `full/vehicle.wgsl`. Values of a command program are in `ProgramPacket` and `full/program.rs`.
3. A constant that the CPU also uses is an `override` in the shader and an entry in `Features::constants`. Do not type the number twice.
4. The expected value in `full/tests/shader.rs`.

Reports: the compiler until the packet names the field. `storage_layouts_match` for different lengths, `packed_rows_reach_the_member_of_that_name` for a wrong place, `every_pipeline_variant_is_valid_and_uses_all_bindings` for a shader that does not compile or a missing constant. These tests need no graphics card.

By hand: use the value in the shader, run the hardware tests, and compare with the CPU. The allowed difference is in `metrics.rs` of `vms-compute`. If a command takes longer now, lower the limits in `full/limits.rs`: Windows resets a graphics card that does not answer.

### CLI command

1. `vms-cli`: a file in `commands/` with a struct for the arguments and `run`:

```rust
/// Print the distance between two points of a map
#[derive(Args)]
pub(crate) struct Distance { map: PathBuf }

impl Distance {
    pub(super) fn run(self, _runs: &Path) -> Result<Value> { .. }
}
```

2. `commands.rs`: `mod distance;` and, as the last line of `commands!`, `distance::Distance,`.

Answer with `reply::body`, refuse with `reply::invalid`, read and write files with the functions in `io.rs`. They set the exit code, and `io::hand_over` writes only to a new file.

Reports: a file without a line in `commands!` gives the warning "method `run` is never used", which clippy treats as an error. A wrong signature is an error in the macro.

By hand: without a `mod` line the file is silently not built. The comment on the struct is the help text, and nothing reports a missing one. Add a test in `crates/vms-cli/tests`, a `@case` in `tools/compare_cli.py` and a line in the manual. `compare_cli.py` compares by position, so a command in the middle of the table shows up as a difference in every later help text.

### Controller

1. `vms-lab`: a file in `control/`, and its settings in `Lab` (`experiment.rs`) or `World` (`world.rs`) with `#[serde(default, skip_serializing_if = ..)]`.
2. `control.rs`: which controllers can work together in `check`, and the commands in `Control::decide`.
3. `session/store.rs`: `first_version`.
4. `vms-cli`: `commands/lab.rs`. `vms-desktop`: `relate_runs` in `results/compare/relation.rs`.

Reports: the compiler for steps 2 to 4. `crates/vms-lab/tests/reference.rs` when an experiment without the controller is stored differently.

By hand: `estimated_bytes` in `experiment.rs` if it keeps a history, a refusal in `lab_issue` of the desktop, [controller.md](controller.md) and [lab-cli.md](lab-cli.md).

### Sensor kind

1. `vms-lab`: a row in `kinds!` in `world/sensor.rs` with its name, usual settings and what it measures.
2. `world/spot.rs`: its mounting height in `mount`.
3. `vms-desktop`: `kind_color` in `world_editor/sensors.rs`.
4. The name in `the_names_in_files_stay` and in the manuals.

Reports: the compiler for steps 2 and 3. `the_names_in_files_stay` and `the_manuals_name_every_kind` for step 4, the second one also for wrong figures in [virtual-sensors.md](virtual-sensors.md). A quantity that no kind measured before also needs `Measures`, `Measurement` and `disturb`.

### Obstacle kind

1. `vms-lab`: a row in `kinds!` in `map.rs` with its name and usual size.
2. `vms-desktop`: the symbol in `map_editor/canvas.rs` and the 3D shape in `scene/things.rs`.
3. The name in `the_names_in_files_stay`, [map-cli.md](map-cli.md) and [map-format.md](map-format.md).

Reports: the compiler for step 2. A test checks that the shape fills its box. `the_names_in_files_stay` and `the_manuals_name_every_kind` for step 3.

By hand: the list of kinds in `map_edit` of `tools/compare_cli.py`. Versions before yours refuse a map with the new kind.

### Scenario

1. `vms-runner`: an entry in `full/scenarios/list.rs`. Set the grip before the steering or braking that depends on it. Append it: the first five keep their order.
2. `vms-desktop`: the two signals to show first in `Signal::for_scenario` (`results/signals/catalog.rs`).

Reports: `list_is_complete_and_distinct` checks the length of the title, that names and inputs differ, and the number of scenarios. It allows 50, which is the present number, so raise it on purpose. `recommendations_cover_the_library_and_follow_the_driven_axle` for step 2.

By hand: the number 50 in `tools/package_windows.py`, `tools/check_kit.py` and the README, the table in [scenarios.md](scenarios.md). `QUICK` in `app/sidebar.rs` if it belongs in the side bar.

### Settings page

1. `vms-desktop`: a file in `pages/` with a `draw` function on `Workbench`, its `mod` line and a row in `PAGES` (`pages.rs`).
2. The name in `every_panel_opens_its_page_part_or_window`.

Reports: that test, and `the_details_of_every_page_are_kept` until the settings file keeps the open details of the page.

By hand: `TEST_PAGES` and `EQUIPMENT_PAGES` in `workspace/preferences.rs` are saved as arrays of fixed length. Do not make them longer. The settings of earlier versions would be lost, which `settings_of_earlier_versions_open_and_keep_every_value` shows. Give the new page a third list with a field of its own and `#[serde(default)]`.

### Result tab

1. `vms-desktop`: a file in `results/` with its `draw` function, its `mod` line and a row in `RESULTS` (`results.rs`). `needs` says when the planned test takes its place, `export` what the export button saves.
2. The name in `every_result_has_one_row_and_opens_by_its_name`.

Reports: that test. A new kind of `Export` does not compile until `app/files.rs` saves it.

### Graph signal

1. `vms-desktop`: an entry in `signals!` in `results/signals/catalog.rs` with name, unit, value and explanation.
2. The identifier in `the_settings_file_keeps_its_signal_names`. The settings file stores it, so it never changes again.

By hand: `METRICS` in `results/compare/data.rs` if runs are compared by it, the number of signals in [workbench.md](workbench.md). A signal that the CSV file should hold is a change of the format and belongs to a new model version.

### Camera view

1. `vms-desktop`: a row in `VIEWS` in `scene/camera.rs`. The numbers are for the sedan and are scaled for other cars.
2. The name in `every_view_opens_by_its_name_and_traffic_or_a_map_is_seen_from_behind`.

The button and `--view` come from the row. The row of buttons changes, so the UI dump differs.

### Road surface or weather

The look of the road follows its friction. A covering changes the picture and the buttons, not the physics.

1. `vms-desktop`: a row in `COVERINGS` in `scene/weather.rs`, ordered from the least to the most slippery, and the length of the array. `friction` holds the coefficient at which it starts to show and the one at which it is complete. Keep that range between those of its neighbours.
2. `scene/shader/weather.wgsl`: the constant with the same number, the components of `Cover`, and the look in `covered` and `track_left`. `scene/shader/track.wgsl` reads the coverings as well.
3. The lists in `scene/uniforms/tests.rs` and the friction tables in the tests of `scene/weather.rs`.

Reports: the compiler where `Weather::new` mixes the sky. `kinds_styles_and_counts_are_those_of_the_shader`, `every_uniform_lies_where_the_shader_reads_it` and `friction_selects_the_look` until the shader and the lists agree. There is room for four coverings.

### Message to the user

- Refusal of a library: an English text that starts with the path of the field, such as "traffic/0/id needs 1 to 64 printable characters". The desktop shows it with Korean advice, which it selects by that start. Add a branch and a test row in `workspace/messages.rs` of `vms-desktop`. Without a branch a general sentence appears, and nothing reports that.
- Warning about a finished run: a variant of `Warning` in `experiment/warnings.rs` of `vms-lab`, its English text, its line in `collect`, and the Korean text in `workspace/messages.rs`. The compiler asks for both texts. Nothing reports a warning that `collect` never returns. Add the text to `the_stored_texts_stay`. Runs store it, so it never changes again.
- Names of kinds that several pages show are in `ui/names.rs`.

## Checks before a push

Times are from a desktop PC with 16 logical processors and an RTX 4060, after a build of the same tree. A change in `vms-vehicle` adds one to two minutes of compiling.

| Check | Command | Time |
|---|---|---|
| Format | `cargo fmt --check` | 2 s |
| Lints | `cargo clippy --release --locked --all-targets --workspace -- -D warnings` | 30 s |
| Tests | `python -B tools/run_tests.py` | 45 s |
| Manuals | `python -B tools/check_docs.py` | 1 s |
| Every bit of the solvers | `cargo run --release -p vms-compute --example fingerprint -- check DIR` | 10 s |
| The same on the GPU | the same with `--gpu` and another `DIR` | 10 s |
| Output of the CLI | `python -B tools/compare_cli.py OLD\vms.exe target\release\vms.exe` | 90 s |
| Every screen as text | `cargo test --release -p vms-desktop ui_dump -- --ignored --nocapture` | 30 s |
| Pictures of the 3D view and of the vehicle lists | `cargo test --release -p vms-desktop ::save_ -- --ignored --nocapture` | 5 s |
| GPU kernels | `cargo test --release -p vms-gpu -p vms-compute -- --include-ignored --test-threads=1` | 20 s |
| Scenarios on the GPU | `cargo test --release -p vms-runner --test driving_hardware -- --include-ignored --test-threads=1` | 35 s |

Run one GPU check at a time. A test that computes on the graphics card fails with `GpuBusy` while another VMS process, for example a second checkout, computes there. Drawing or another program on the card does not disturb it.

`run_tests.py` takes `-p CRATE` and a filter while you work. `compare_cli.py --only map` runs a part of the list.

| Change in | Besides format, lints and tests |
|---|---|
| Manuals only | only the check of the manuals |
| `vms-engine`, `vms-vehicle` | fingerprint on CPU and GPU, CLI, both GPU tests |
| `vms-gpu`, `vms-compute` | fingerprint on CPU and GPU, CLI with `--gpu`, both GPU tests |
| `vms-exchange`, `vms-runner`, `vms-lab`, `vms-cli` | CLI |
| `vms-desktop` without `scene/`, `vehicle/`, `stage.rs` | screens |
| `scene/`, `vehicle/`, `stage.rs` | screens and pictures |
| `vms-desktop` timing code | lints again with `--features vms-desktop/frame-timing` |
| `vms-simulink`, `vms-fmi2` | [Simulink](../simulink/README.md) and [FMU](interop.md) checks |

### Make a reference

The comparisons need the output of the commit before your change, from the same PC. Never commit it: it depends on the graphics driver and the maths library.

1. Check out the earlier commit, for example with `git worktree add`.
2. Run `fingerprint -- save DIR`, once more with `--gpu` and another folder. Build `vms-cli` and keep `vms.exe`. `compare_cli.py` wants the same file name on both sides, so put it into a folder of its own.
3. For the screens set `VMS_UI_OUT` to the absolute path of a new folder and run the command of the table. For the pictures the variable is `VMS_SCENE_OUT`.
4. After your change, set `VMS_UI_OUT` or `VMS_SCENE_OUT` to another new folder and `VMS_UI_BASE` or `VMS_SCENE_BASE` to the reference. The test lists every difference and fails if there is one.

If a difference is intended, look at all of it, say in the commit what changed, and use the new output as the next reference.

## Pitfalls

- **The order of fields is a format.** Hashes of plans and runs are taken over the serialised text. Do not sort the fields of a stored structure.
- **Harmless rewrites change bits.** `a * b + a * c` is not `a * (b + c)` in floating point. Run the fingerprint after every edit of a formula or a loop.
- **Exact digests depend on the maths library.** `sin`, `atan` and `hypot` come from the platform. A test with exact digests that fails on another system is not a defect by itself.
- **One wgpu instance per process.** The NVIDIA driver can crash when the last instance goes away while others start. Take the adapter from `adapter.rs` in `vms-gpu`. The tests share one device.
- **A new field in a settings file needs `#[serde(default)]`.** Without it the whole file of an earlier version is set aside.
- **Tests never touch the folders of the user.** Take paths from `Paths` in `workspace/paths.rs` and give the test a temporary folder.
- **Never walk over all samples in a frame.** A run can have 40,001 of them. Reduce once and keep the result, as `results/signals/curve.rs` does, and share the run with `Arc`.
- **A warning text in a stored run is compared** when the run is opened again. Correcting a typing error in one makes earlier runs unreadable.
- **Tests that can no longer fail.** After writing a test for a list or a table, break the code once and see the test fail.
