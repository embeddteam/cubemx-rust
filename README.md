# cubemx-rust

Rust-библиотека для сборки CMake-проектов STM32CubeMX из Cargo. Из скрипта `build.rs` можно собрать прошивку, сгенерировать Rust-привязки к C-заголовкам через `bindgen` или скопировать `compile_commands.json` для редактора. Каждый из этих шагов можно использовать отдельно.

## Сборка прошивки из Cargo

Добавьте библиотеку в `Cargo.toml` своего проекта как зависимость скрипта сборки.

```toml
[build-dependencies]
cubemx-rust = { git = "https://github.com/embeddteam/cubemx-rust.git" }
```

Пример предполагает, что CMake-проект лежит в каталоге `firmware/` рядом с `Cargo.toml`, а его пресет `Debug` выбирает Ninja и кросс-компилятор Arm GNU. Для проектов из репозитория нужны CMake 3.22 или новее, Ninja и Arm GNU Toolchain с newlib-nano. Добавьте инструменты в `PATH`.

Создайте `build.rs` рядом с `Cargo.toml`.

```rust
use cubemx_rust::Cmake;
use std::env;
use std::path::{Path, PathBuf};

fn main() {
    let firmware = Path::new("firmware");
    let build_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cmake");
    let cmake = Cmake {
        program: Path::new("cmake"),
        source_dir: firmware,
        build_dir: &build_dir,
    };

    println!("cargo:rerun-if-changed=firmware");
    cmake.configure(["--preset", "Debug"]);
    cmake.build(std::iter::empty::<&str>());
}
```

При запуске `cargo build` CMake соберёт цель по умолчанию в `OUT_DIR/cmake`. Чтобы скопировать базу команд компиляции в корень Cargo-проекта, передайте `-DCMAKE_EXPORT_COMPILE_COMMANDS=ON` в `configure` и после сборки вызовите `cmake.publish_compile_commands(Path::new("compile_commands.json"))`.

## Привязки к C-заголовкам

Для генерации привязок установите `libclang`. Метод `cmake.build_settings()` читает настройки из файла `cargo-build.txt`, который ваш CMake-проект должен записать в каталог сборки. Формат файла — UTF-8, по одной записи `ключ=значение` на строку.

| Ключ | Значение | Сколько записей |
| --- | --- | --- |
| `compiler` | Абсолютный путь к GCC для целевой платформы | Одна |
| `linker_script` | Абсолютный путь к основному скрипту линковщика | Одна |
| `clang_arg` | Один аргумент для разбора заголовков, например `-DSTM32G071xx` | Ноль или больше |
| `link_arg` | Один аргумент линковки | Ноль или больше |
| `input` | Абсолютный путь к файлу или каталогу, изменения которого должен отслеживать Cargo | Ноль или больше |

Если CMake экспортирует эти настройки, добавьте в `main` после конфигурации следующий фрагмент. В примере `wrapper.h` лежит рядом с `Cargo.toml` и включает нужные C-заголовки.

```rust
let settings = cmake.build_settings();
settings.watch_inputs();
println!("cargo:rerun-if-changed=wrapper.h");

let builder = cubemx_rust::bindgen::Builder::default()
    .use_core()
    .header("wrapper.h");
let bindings = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("bindings.rs");
cubemx_rust::generate_bindings(settings.configure_bindgen(builder), &bindings);
```

`configure_bindgen` запрашивает у GCC целевую платформу и sysroot, затем передаёт в Clang аргументы `clang_arg` в порядке записи. Сгенерированные объявления можно подключить в Rust через `include!(concat!(env!("OUT_DIR"), "/bindings.rs"))`.

## Тесты

Запустите `cargo test --locked` из корня репозитория для быстрой проверки. Полный прогон также собирает пять прошивок STM32 и проверяет, что каждая сборка создала ELF-файл.

```sh
cargo test --locked -- --include-ignored
```

Список плат и периферии приведён в [описании тестовых проектов](tests/README.md).
