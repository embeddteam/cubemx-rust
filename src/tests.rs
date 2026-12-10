use super::*;
use std::{env, fs::File, time::SystemTime};
use tempfile::tempdir;

// Reduced cargo-build.txt records based on the G071 and H743 template examples.
#[test]
fn g071_settings_handle_crlf_and_paths_with_spaces() {
    let root = env::temp_dir().join("G071 SPI DMA");
    let compiler = root.join("GNU tools/arm-none-eabi-gcc");
    let script = root.join("STM32G071xx_FLASH.ld");
    let input = root.join("Drivers/STM32G0xx_HAL_Driver/Src/stm32g0xx_hal_spi.c");
    let records = format!(
        "compiler={}\r\nlinker_script={}\r\nclang_arg=-mcpu=cortex-m0plus\r\n\
         clang_arg=-DSTM32G071xx\r\nlink_arg=--specs=nano.specs\r\ninput={}\r\n",
        compiler.display(),
        script.display(),
        input.display()
    );
    let settings = BuildSettings::parse(&records).unwrap();
    assert_eq!(settings.compiler, compiler);
    assert_eq!(settings.linker_script, script);
    assert_eq!(
        settings.clang_args,
        ["-mcpu=cortex-m0plus", "-DSTM32G071xx"]
    );
    assert_eq!(settings.link_args, ["--specs=nano.specs"]);
    assert_eq!(settings.inputs, [input]);
}

#[test]
fn h743_settings_preserve_link_options_and_inputs() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let script = root.join("STM32H743xx_FLASH.ld");
    let sdmmc = format!("-T{}", root.join("cmake/sdmmc-ram.ld").display());
    let fatfs = root.join("FATFS/App/fatfs.c");
    let freertos = root.join("Middlewares/Third_Party/FreeRTOS/Source/include");
    fs::write(
        root.join("cargo-build.txt"),
        format!(
            "compiler={}\nlinker_script={}\nlink_arg=-mfpu=fpv5-d16\n\
         link_arg=-mfloat-abi=hard\nlink_arg={sdmmc}\ninput={}\ninput={}\n",
            root.join("arm-none-eabi-gcc").display(),
            script.display(),
            fatfs.display(),
            freertos.display()
        ),
    )
    .unwrap();
    let cmake = Cmake {
        program: Path::new("cmake"),
        source_dir: root,
        build_dir: root,
    };
    let settings = cmake.build_settings();
    assert_eq!(settings.linker_script, script);
    assert_eq!(
        settings.link_args,
        ["-mfpu=fpv5-d16", "-mfloat-abi=hard", &sdmmc]
    );
    assert_eq!(settings.inputs, [fatfs, freertos]);
}

#[test]
fn malformed_settings_are_rejected() {
    let path = env::temp_dir();
    let compiler = format!("compiler={}\n", path.display());
    let script = format!("linker_script={}\n", path.display());
    let valid = format!("{compiler}{script}");
    for records in [
        compiler.clone(),
        script.clone(),
        format!("{valid}{compiler}"),
        format!("{valid}{script}"),
        format!("{valid}input=Core/main.c"),
        format!("{valid}clang_arg="),
        format!("{valid}input"),
        format!("{valid}other=value"),
    ] {
        assert!(BuildSettings::parse(&records).is_err(), "{records}");
    }
}

#[test]
fn compile_commands_are_published_only_when_changed() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let cmake = Cmake {
        program: Path::new("cmake"),
        source_dir: root,
        build_dir: root,
    };
    let source = root.join("compile_commands.json");
    let dest = root.join("editor/compile_commands.json");
    fs::write(&source, "[]").unwrap();
    cmake.publish_compile_commands(&dest);
    assert_eq!(fs::read(&dest).unwrap(), b"[]");

    let file = File::options().write(true).open(&dest).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    let previous = file.metadata().unwrap().modified().unwrap();
    drop(file);
    cmake.publish_compile_commands(&dest);
    assert_eq!(fs::metadata(&dest).unwrap().modified().unwrap(), previous);

    fs::write(&source, "[]\n").unwrap();
    cmake.publish_compile_commands(&dest);
    assert_eq!(fs::read(&dest).unwrap(), b"[]\n");
}

#[test]
#[ignore = "requires CMake, Ninja and Arm GNU"]
fn build_bundled_cubemx_projects() {
    let projects = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projects");
    for name in [
        "F103_USB_CDC",
        "F303_GPIO",
        "F407_LwIP",
        "G071_SPI_DMA",
        "H743_FatFs_FreeRTOS",
    ] {
        let work = tempdir().unwrap();
        let archive = projects.join(format!("{name}.tar.xz"));
        run(Command::new("cmake")
            .args(["-E", "tar", "xf"])
            .arg(archive)
            .current_dir(work.path()));
        let source = work.path().join(name);
        let build = work.path().join("build");
        let cmake = Cmake {
            program: Path::new("cmake"),
            source_dir: &source,
            build_dir: &build,
        };
        cmake.configure(["--preset", "Debug"]);
        cmake.build(["--target", name]);
        let elf = fs::read(build.join(format!("{name}.elf"))).unwrap();
        assert!(elf.starts_with(b"\x7fELF"), "{name}");
    }
}
