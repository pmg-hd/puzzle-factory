# Building

Everything the game needs is in the repository and gets embedded, so the result is a
single program. Cargo compiles SDL3 from source. The first release build takes some
minutes, later ones much less.

You always need [Rust](https://rustup.rs) 1.89 or newer, CMake and a C compiler.

## Linux

Install the libraries that SDL3 looks for. On Debian and Ubuntu (CI runs this on
Ubuntu 24.04):

```sh
sudo apt-get install -y cmake build-essential pkg-config libasound2-dev libpulse-dev \
    libudev-dev libdbus-1-dev libxkbcommon-dev libwayland-dev libx11-dev libxext-dev \
    libxrandr-dev libxcursor-dev libxi-dev libxss-dev libxfixes-dev libxtst-dev \
    libdrm-dev libgbm-dev libibus-1.0-dev
```

Then build and run:

```sh
cargo run --release
```

The program is `target/release/puzzle-factory`. It needs a Vulkan driver.

## Windows

From Linux, with the package `mingw-w64` (CI runs this for every download):

```sh
tools/build_windows.sh
```

The result is `dist/puzzle-factory.exe`, an x86_64 program that uses Direct3D 12 or
Vulkan. The script fails if the program would need a DLL that players do not have.

`cargo build --release -p pf-game` should also work on Windows itself, with CMake and
the C++ build tools of Visual Studio. This is not tested automatically.

## Android

You need a JDK 17 or newer and the Android SDK with platform 36, build tools 36 and
NDK r28 or newer. With `ANDROID_HOME` and `ANDROID_NDK_HOME` set (CI runs this for
every download):

```sh
tools/build_android.sh
```

The script installs `cargo-ndk` if it is missing. It optimises more than an ordinary
release build and takes a few minutes longer. The result is
`dist/puzzle-factory.apk` for arm64-v8a; name other ABIs as arguments, such as
`x86_64` for an emulator. Without the variables described in
[RELEASING.md](RELEASING.md#signing-the-apk) the APK is signed with your local debug
key.

These scripts check the result. CI runs both, the second one on an emulator:

```sh
tools/check_apk.sh dist/puzzle-factory.apk arm64-v8a
tools/test_android.sh dist/puzzle-factory.apk screenshot.png
```

## Tests

CI runs these for the whole workspace. While working on one crate, name it instead,
as in `cargo test -p pf-core`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The game can render without a window, which only takes a Vulkan driver, also one in
software:

```sh
cargo run --release -- --shot title.png --frames 30
```

[ARCHITECTURE.md](ARCHITECTURE.md#running-without-a-player) lists the options for
screenshots and scripted input.

## Developer commands

`cargo xtask help` lists the commands for shaders, textures and packages; see
[ASSETS.md](ASSETS.md). After changing a dependency, update the list of licences:

```sh
cargo xtask licenses
```

`cargo xtask licenses --check` changes nothing and fails if the list is outdated or a
crate has a licence that somebody has to look at first.
