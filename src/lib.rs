//! CMake and bindgen helpers for Cargo build scripts.
//!
//! The caller supplies the toolchain, build flags, input paths, and Cargo
//! linking directives. Each build step can be used independently.

pub use bindgen;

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
