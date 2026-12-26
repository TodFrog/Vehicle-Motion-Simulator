//! Run only fixed programs and arguments in a private workspace. Publish bytes
//! with the same exclusive creation policy as a recorded CSV.
use super::{Control, Decision, Engine, Output, Task, Trace};
use eframe::egui::ColorImage;
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use vms_runner as runner;

const HELPERS: [(&str, &[u8]); 3] = [
    (
        "plot_signals.py",
        include_bytes!("../../../../../tools/plot_signals.py"),
    ),
    (
        "plot_excel.py",
        include_bytes!("../../../../../tools/plot_excel.py"),
    ),
    (
        "plot_matlab.py",
        include_bytes!("../../../../../tools/plot_matlab.py"),
    ),
];

fn check(stop: &Control) -> Result<(), String> {
    if stop.get() == Some(&Decision::Cancel) {
        return Err("그래프 작업을 취소했습니다.".into());
    }
    Ok(())
}

fn execute(
    dir: &Path,
    program: &Path,
    args: &[&str],
    stop: &Control,
    seconds: u64,
) -> Result<(), String> {
    check(stop)?;
    let log = dir.join("error.log");
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| format!("{} 실행 실패: {e}", program.display()))?;
    let start = Instant::now();
    loop {
        let status = child.try_wait();
        if let Ok(Some(code)) = status {
            if code.success() {
                return check(stop);
            }
            let mut bytes = Vec::new();
            if let Ok(file) = fs::File::open(&log) {
                let _ = file.take(2048).read_to_end(&mut bytes);
            }
            return Err(format!(
                "{} ({code})\n{}",
                program.display(),
                String::from_utf8_lossy(&bytes).trim()
            ));
        }
        // MATLAB may start a separate process. Let its launcher reap it and
        // discard the result. Never terminate a tree or other MATLAB sessions.
        let abort = args.first() != Some(&"-batch") && check(stop).is_err();
        if status.is_err() || abort || start.elapsed().as_secs() >= seconds {
            if child.kill().is_ok() {
                let _ = child.wait();
            }
            check(stop)?;
            status.map_err(|e| e.to_string())?;
            return Err(format!(
                "{} 실행 시간이 {seconds}초를 초과했습니다.",
                program.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(75));
    }
}

// Never pass a bare program name to CreateProcess, which also searches the current directory.
fn programs(variable: &str, names: &[&str]) -> Result<Vec<PathBuf>, String> {
    if let Some(value) = env::var_os(variable) {
        let path = PathBuf::from(value);
        if !path.is_absolute()
            || !path.is_file()
            || (cfg!(windows)
                && !path
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        {
            return Err(format!("{variable}에 실행 파일의 절대 경로를 지정하세요."));
        }
        return Ok(vec![path]);
    }
    let mut paths = Vec::new();
    let mut add = |file: PathBuf| {
        if file.is_absolute() && file.is_file() && !paths.contains(&file) {
            paths.push(file);
        }
    };
    if cfg!(windows)
        && variable == "VMS_PYTHON"
        && let Some(base) = env::var_os("LOCALAPPDATA").map(PathBuf::from)
    {
        let root = base.join("Programs/Python");
        add(root.join("Python310/python.exe"));
        if root.is_absolute()
            && let Ok(dirs) = fs::read_dir(root)
        {
            for dir in dirs.flatten() {
                if dir.file_name().to_string_lossy().starts_with("Python3") {
                    add(dir.path().join("python.exe"));
                }
            }
        }
    }
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        if cfg!(windows) && dir.ends_with("Microsoft/WindowsApps") {
            continue; // App execution aliases may launch the Store.
        }
        for name in names {
            add(dir.join(name));
        }
    }
    Ok(paths)
}

fn python(dir: &Path, stop: &Control, plot: bool) -> Result<PathBuf, String> {
    let names: &[&str] = if cfg!(windows) {
        &["python.exe"]
    } else {
        &["python3", "python"]
    };
    let mut reason = String::new();
    let probe = if plot {
        "import sys; sys.version_info >= (3, 10) or sys.exit('Python 3.10+'); import matplotlib"
    } else {
        "import sys; sys.version_info >= (3, 10) or sys.exit('Python 3.10+')"
    };
    for program in programs("VMS_PYTHON", names)? {
        if let Err(error) = execute(
            dir,
            &program,
            &["-I", "-B", "-X", "utf8", "-c", probe],
            stop,
            20,
        ) {
            check(stop)?;
            reason = error;
            continue;
        }
        return Ok(program);
    }
    let needed = if plot {
        "Python과 Matplotlib"
    } else {
        "Python"
    };
    Err(format!(
        "{needed} 설치를 확인하고 VMS_PYTHON에 Python 실행 파일의 절대 경로를 지정하세요.\n{reason}"
    ))
}

fn png(bytes: &[u8]) -> Result<ColorImage, String> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = [reader.info().width as usize, reader.info().height as usize];
    if size.iter().any(|&v| v == 0 || v > 4096) {
        return Err("그래프 PNG 크기를 확인하세요.".into());
    }
    let mut data = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    match info.color_type {
        png::ColorType::Rgb => Ok(ColorImage::from_rgb(size, &data)),
        png::ColorType::Rgba => Ok(ColorImage::from_rgba_unmultiplied(size, &data)),
        _ => Err("그래프 PNG의 색 형식을 읽을 수 없습니다.".into()),
    }
}

fn save(path: PathBuf, bytes: &[u8], stop: &Control) -> Result<Output, String> {
    stop.set(Decision::Save)
        .map_err(|_| "그래프 작업을 취소했습니다.")?;
    runner::write_new(&path, bytes).map_err(|e| e.to_string())?;
    Ok(Output::Saved(path))
}

pub(super) fn run(trace: &Trace, task: Task, stop: &Control) -> Result<Output, String> {
    let (engine, file) = match task {
        Task::Preview(Engine::Matplotlib) => ("matplotlib", "figure.png"),
        Task::Excel(_) => ("excel", "figure.xlsx"),
        Task::Script(_) | Task::Preview(Engine::Matlab) => ("matlab", "vms_plot.m"),
        Task::SavePng(path, bytes) => return save(path, &bytes, stop),
    };
    check(stop)?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = tmp.path();
    let program = python(dir, stop, engine == "matplotlib")?;
    for (name, source) in HELPERS {
        fs::write(dir.join(name), source).map_err(|e| e.to_string())?;
    }
    let input = trace.json()?;
    fs::File::create_new(dir.join("input.json"))
        .and_then(|mut f| f.write_all(&input))
        .map_err(|e| e.to_string())?;
    execute(
        dir,
        &program,
        &[
            "-I",
            "-B",
            "-X",
            "utf8",
            "plot_signals.py",
            "--input",
            "input.json",
            "--engine",
            engine,
            "--output",
            file,
        ],
        stop,
        90,
    )?;
    let output = if matches!(task, Task::Preview(Engine::Matlab)) {
        let name = if cfg!(windows) {
            "matlab.exe"
        } else {
            "matlab"
        };
        let matlab = programs("VMS_MATLAB", &[name])?.into_iter().next().ok_or(
            "MATLAB을 찾지 못했습니다. VMS_MATLAB에 실행 파일의 절대 경로를 지정하거나 .m 파일로 저장하세요."
        )?;
        execute(
            dir,
            &matlab,
            &["-batch", "vms_png=true;run('vms_plot.m')"],
            stop,
            180,
        )?;
        "figure.png"
    } else {
        file
    };
    let bytes =
        runner::read_file(&dir.join(output), 128 * 1024 * 1024).map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Err("생성된 그래프 파일이 비어 있습니다.".into());
    }
    match task {
        Task::Preview(engine) => {
            let image = png(&bytes)?;
            Ok(Output::Preview(engine, Arc::new(bytes), image))
        }
        Task::Script(path) | Task::Excel(path) => save(path, &bytes, stop),
        Task::SavePng(..) => unreachable!(),
    }
}
