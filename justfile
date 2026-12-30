set windows-shell := ["nu", "-c"]

# Show available commands.
default:
    @just --list

# Install or update the AI design skill in ~/.agents/skills.
install-skill:
    nu scripts/install-skill.nu

# Install or update the AI design skill in a specified skills directory.
install-skill-to directory:
    nu scripts/install-skill.nu {{quote(directory)}}

# Build the Linux release binary.
build-linux:
    nu scripts/build.nu

# Run on an Android device or emulator, optionally selected by ADB serial.
run-android device="":
    solor run android -p rovar --bin rovar --locked --app-name Rovar {{if device == "" { "" } else { "--device " + quote(device) }}}

# Build an installable APK with optimized Rust and Android debug signing.
build-android abi="arm64-v8a":
    solor build android -p rovar --bin rovar --locked --app-name Rovar --profile release --abi {{quote(abi)}} --out-dir dist/rovar-android

# Package all Windows formats.
build-windows:
    nu scripts/build.nu windows

build-windows-zip:
    nu scripts/build.nu windows zip

build-windows-setup:
    nu scripts/build.nu windows setup

# Package all Linux formats.
build-linux-all:
    nu scripts/build.nu all

build-linux-appimage:
    nu scripts/build.nu appimage

build-linux-tar:
    nu scripts/build.nu tar.gz

build-linux-rpm:
    nu scripts/build.nu rpm

build-linux-deb:
    nu scripts/build.nu deb

build-linux-arch:
    nu scripts/build.nu arch

# Package all macOS formats.
build-macos:
    nu scripts/build.nu macos

build-macos-app:
    nu scripts/build.nu macos app

build-macos-zip:
    nu scripts/build.nu macos zip

build-macos-dmg:
    nu scripts/build.nu macos dmg

# Build the Web release.
build-web:
    solor build web -p rovar --locked --out-dir dist/rovar-web

# Build the server with the Web editor embedded.
build-server:
    nu scripts/server.nu

# Start the Web development server.
serve:
    solor run web -p rovar --locked
