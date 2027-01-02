set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

editor := "-p rovar --bin rovar --locked"
server := if os() == "windows" { "rovar-server.exe" } else { "rovar-server" }
copy := if os() == "windows" { "Copy-Item" } else { "cp" }
move := if os() == "windows" { "Move-Item -Force" } else { "mv -f" }

# Show available commands.
default:
    @just --list

# Install the Solor CLI at the workspace's locked revision.
install-solor:
    cargo install --locked --git https://github.com/cradiy/solor.git --rev {{ quote(replace_regex(`cargo pkgid --locked solor`, '.*rev=([0-9a-f]+)#.*', '$1')) }} cargo-solor --bin solor

# Install or update the AI design skill in ~/.agents/skills.
install-skill:
    nu scripts/install-skill.nu

# Install or update the AI design skill in a specified skills directory.
install-skill-to directory:
    nu scripts/install-skill.nu {{ quote(directory) }}

# Run the desktop editor.
run:
    solor run desktop {{ editor }}

_package platform format:
    solor build {{ platform }} {{ editor }} --format {{ quote(format) }} --out-dir dist

# Package for the host platform. Pass all or a comma-separated list of formats.
build format="dir": (_package "desktop" format)

# Stage the Linux release binary and desktop files.
build-linux: (_package "linux" "dir")

# Package all Linux formats.
build-linux-all: (_package "linux" "all")

build-linux-appimage: (_package "linux" "appimage")

build-linux-tar: (_package "linux" "tar.gz")

build-linux-rpm: (_package "linux" "rpm")

build-linux-deb: (_package "linux" "deb")

build-linux-arch: (_package "linux" "pkg.tar.zst")

# Package all Windows formats.
build-windows: (_package "windows" "all")

build-windows-zip: (_package "windows" "zip")

build-windows-setup: (_package "windows" "setup")

# Package all macOS formats.
build-macos: (_package "macos" "all")

build-macos-app: (_package "macos" "app")

build-macos-zip: (_package "macos" "zip")

build-macos-dmg: (_package "macos" "dmg")

# Run on an Android device or emulator, optionally selected by ADB serial.
run-android device="":
    solor run android {{ editor }} --app-name Rovar {{ if device == "" { "" } else { "--device " + quote(device) } }}

# Build an installable APK with optimized Rust and Android debug signing.
build-android abi="arm64-v8a":
    solor build android {{ editor }} --app-name Rovar --profile release --abi {{ quote(abi) }} --out-dir dist/rovar-android

# Build the Web release.
build-web:
    solor build web {{ editor }} --out-dir dist/rovar-web

# Build the server with the Web editor embedded.
build-server:
    solor build web {{ editor }} --features web-server --out-dir dist/server-web
    cargo build --locked --release -p rovar-server --bin rovar-server --features embedded-web
    {{ copy }} crates/rovar-server/rovar-server.example.toml dist/
    {{ copy }} {{ quote(env("CARGO_TARGET_DIR", "target") / "release" / server) }} dist/rovar-server.new
    {{ move }} dist/rovar-server.new dist/{{ server }}

# Start the Web development server.
serve:
    solor run web {{ editor }}
