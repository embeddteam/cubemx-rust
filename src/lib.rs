//! CMake and bindgen helpers for Cargo build scripts.
//!
//! Each build step can be used independently. A CMake project can export its
//! compiler, bindgen arguments, link arguments, and build inputs for Cargo.

pub use bindgen;

#[cfg(test)]
mod tests;

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

/// A CMake invocation with separate source and build directories.
pub struct Cmake<'a> {
    pub program: &'a Path,
    pub source_dir: &'a Path,
    pub build_dir: &'a Path,
}

impl Cmake<'_> {
    /// Configure the project with additional CMake arguments.
    pub fn configure(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) {
        run(Command::new(self.program)
            .arg("-S")
            .arg(self.source_dir)
            .arg("-B")
            .arg(self.build_dir)
            .args(args));
    }

    /// Build the configured project with additional CMake build arguments.
    pub fn build(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) {
        run(Command::new(self.program)
            .arg("--build")
            .arg(self.build_dir)
            .args(args));
    }

    /// Read settings exported to `cargo-build.txt` by CMake.
    ///
    /// The file uses one UTF-8 `key=value` record per line. The required
    /// singleton keys are `compiler` and `linker_script`. Repeat `clang_arg`,
    /// `link_arg`, or `input` for each argument or input path, in order.
    /// Paths exported by CMake must be absolute.
    pub fn build_settings(&self) -> BuildSettings {
        let path = self.build_dir.join("cargo-build.txt");
        let contents = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        BuildSettings::parse(&contents)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    /// Publish CMake's compile database when its contents have changed.
    ///
    /// The project must enable `CMAKE_EXPORT_COMPILE_COMMANDS`.
    pub fn publish_compile_commands(&self, destination: &Path) {
        static NEXT_TEMPORARY: AtomicUsize = AtomicUsize::new(0);

        let source = self.build_dir.join("compile_commands.json");
        let commands =
            fs::read(&source).unwrap_or_else(|error| panic!("read {}: {error}", source.display()));
        if fs::read(destination).ok().as_ref() == Some(&commands) {
            return;
        }

        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
        }
        let temporary = destination.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
        ));
        let result =
            fs::write(&temporary, commands).and_then(|()| fs::rename(&temporary, destination));
        if let Err(error) = result {
            let _ = fs::remove_file(temporary);
            panic!("publish {}: {error}", destination.display());
        }
    }
}

/// Native build settings exported by the configured CMake project.
pub struct BuildSettings {
    compiler: PathBuf,
    clang_args: Vec<String>,
    inputs: Vec<PathBuf>,
    pub linker_script: PathBuf,
    pub link_args: Vec<String>,
}

impl BuildSettings {
    fn parse(contents: &str) -> Result<Self, String> {
        let mut compiler = None;
        let mut linker_script = None;
        let mut clang_args = Vec::new();
        let mut link_args = Vec::new();
        let mut inputs = Vec::new();
        for (index, line) in contents.lines().enumerate() {
            if line.is_empty() {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .filter(|(_, value)| !value.is_empty())
                .ok_or_else(|| format!("invalid record on line {}", index + 1))?;
            match key {
                "compiler" if compiler.is_none() => compiler = Some(absolute_path(key, value)?),
                "linker_script" if linker_script.is_none() => {
                    linker_script = Some(absolute_path(key, value)?);
                }
                "clang_arg" => clang_args.push(value.to_owned()),
                "link_arg" => link_args.push(value.to_owned()),
                "input" => inputs.push(absolute_path(key, value)?),
                _ => {
                    return Err(format!(
                        "unknown or repeated key {key:?} on line {}",
                        index + 1
                    ))
                }
            }
        }
        Ok(Self {
            compiler: compiler.ok_or("missing compiler")?,
            clang_args,
            inputs,
            linker_script: linker_script.ok_or("missing linker_script")?,
            link_args,
        })
    }

    /// Add GCC's target and system headers, followed by CMake's Clang arguments.
    pub fn configure_bindgen(&self, builder: bindgen::Builder) -> bindgen::Builder {
        let target = run(Command::new(&self.compiler).arg("-dumpmachine"));
        let sysroot = gcc_sysroot(&self.compiler);
        assert!(
            !sysroot.as_os_str().is_empty(),
            "{} reported an empty sysroot",
            self.compiler.display()
        );
        builder
            .clang_arg(format!("--target={}", target.trim()))
            .clang_arg(format!("-isystem{}", sysroot.join("include").display()))
            .clang_args(&self.clang_args)
    }

    /// Rerun the Cargo build script when a CMake source, include directory, or
    /// linker script changes.
    pub fn watch_inputs(&self) {
        for path in self.inputs.iter().chain([&self.linker_script]) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn absolute_path(key: &str, value: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{key} requires an absolute path, got {value:?}"))
    }
}

/// Query the sysroot of a compiler that supports `-print-sysroot`.
pub fn gcc_sysroot(compiler: impl AsRef<OsStr>) -> PathBuf {
    let stdout = run(Command::new(compiler).arg("-print-sysroot"));
    PathBuf::from(stdout.trim())
}

/// Generate Rust bindings using the caller's bindgen configuration.
pub fn generate_bindings(builder: bindgen::Builder, destination: &Path) {
    builder
        .generate()
        .unwrap_or_else(|error| panic!("generate {}: {error}", destination.display()))
        .write_to_file(destination)
        .unwrap_or_else(|error| panic!("write {}: {error}", destination.display()));
}

fn run(cmd: &mut Command) -> String {
    let output = cmd
        .output()
        .unwrap_or_else(|error| panic!("{cmd:?}: {error}"));
    assert!(
        output.status.success(),
        "{cmd:?} ({})\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}
