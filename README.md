# Rovar

English | [简体中文](README.zh-CN.md)

Rovar is a UI design and prototyping tool built with Rust and [Solor](https://github.com/cradiy/solor). Draw screens, reuse components, and connect frames to test an interaction. On desktop, an AI agent can work directly with the layers you select.

The full editor runs on Linux (Wayland), macOS, Windows, desktop browsers, and Android tablets. On Android phones, you can organize projects, inspect individual frames, and play prototypes. The interface is available in English and Simplified Chinese.

![Rovar’s prototype editor connecting a project card in the Android workspace to its preview screen](docs/screenshots/android-prototype.png)

<details>
<summary>More screenshots of Rovar’s Android designs</summary>

![The tablet workspace design with folders and project previews in the same grid](docs/screenshots/tablet-workspace.png)

![Editing a heading in one of three screens for Rovar’s Android prototype player](docs/screenshots/android-player.png)

</details>

## Run the desktop editor

Install stable Rust, [just](https://github.com/casey/just), and the [system dependencies for your platform](.github/actions/setup-rust/action.yml). From the repository root, install the Solor CLI pinned by the workspace and start the editor.

```sh
just install-solor
just run
```

With Nix flakes, use `nix run .#rovar` to launch the editor or `nix develop` for a shell with Solor and just. The flake supports Linux (x86-64 and ARM64) and Apple silicon Macs.

The [previous GPUI editor](crates/rovar-gpui) is kept for reference and is no longer maintained.

## Features

- **Canvas and layout** — Organize frames and layers across pages. Use snapping, distance measurements, alignment, auto layout, grids, and responsive constraints.
- **Vectors and media** — Draw Bézier paths, combine shapes with Boolean operations, and clip artwork with masks. Import SVGs as assets or convert supported shapes into editable paths. Crop images and play audio and video.
- **Text and appearance** — Format or highlight selected text. Layer fills and strokes, edit gradient stops on the canvas, and apply blend modes, shadows, glow, and layer or background blur.
- **Components and styles** — Reuse components and color styles across documents. Switch component variants while keeping matching instance overrides.
- **Prototypes** — Trigger several actions with one click or hover. Open overlays, switch variants, change properties, and control media. Build nested scrolling areas with fixed layers and animate transitions with adjustable timing and easing.
- **Workspaces** — Organize projects in folders, search by project or frame name, and start a presentation from any visible frame. Work locally or sync documents and libraries with a self-hosted server for personal and team workspaces.
- **Export** — Save an editable `.rovar` copy or export a selection as PNG or SVG.

## Try a prototype

1. Choose **New design**. Draw two frames and add a button or shape inside the first.
2. Open **Prototype** in the right panel and set **Starting frame** to the first frame.
3. Select the button or shape. Choose **On click → Add action → Navigate to** and set the second frame as the target.
4. Choose a **Transition** and press **Present**. Click the button or shape to test the interaction. Press **Esc** to return to editing.

## Design with AI

In the desktop editor, open **Settings → AI design** and install or update the [`rovar-design` skill](skills/rovar-design/SKILL.md). Choose your agent's skills folder if it differs from `~/.agents/skills`.

Open a document and start a new session with an agent that supports skills and local commands. Select a card on the canvas and try this prompt.

> Use rovar-design to improve the spacing and typography of the selected card. Keep the existing content.

The agent can inspect the selection, edit layers, import assets, configure interactions, and check rendered previews. You can undo its edits in the editor. For custom integrations, see the [local editor protocol](docs/agent-protocol.md).

To install the skill from source with [just](https://github.com/casey/just) and [Nushell](https://www.nushell.sh/), run `just install-skill` or `just install-skill-to /path/to/skills`.

## Web and Android

Run `just install-solor` from the repository root to install or update the matching CLI.

### Web

Open the experimental Web editor over HTTPS or localhost, preferably in a browser with WebGPU. Use one browser tab per Rovar site. You can open multiple documents inside that tab.

```sh
rustup target add wasm32-unknown-unknown
solor doctor web -p rovar --bin rovar --locked
```

If `wasm-bindgen` is missing or its version differs from `Cargo.lock`, run the install command printed by `solor doctor`.

| Command | Result |
| --- | --- |
| `just serve` | Start the local Web editor at the URL printed in the terminal. Documents stay in this browser. |
| `solor run web -p rovar --bin rovar --locked --features web-server` | Preview the server edition’s sign-in screen without starting a backend. Signing in requires a running Rovar Server. |
| `just build-web` | Build the standalone site in `dist/rovar-web/` with browser storage. |
| `just build-server` | Build Rovar Server with the Web editor embedded. See [server setup](crates/rovar-server/README.md) for PostgreSQL, accounts, and deployment. |

For the local Web editor, export a `.rovar` copy before clearing site data or switching browsers.

### Android

- **Phone** — Open a recent project from **Home** or choose **Play from frame**. Swipe between frames, pinch to zoom, or tap **Play**. In **Workspace**, long-press a file or folder to rename or move it. Change the language or theme in **Settings**.
- **Tablet** — Use the layers panel, inspector, and canvas tools to edit designs and connect frames. Long-press a layer or asset to open its actions.

Install a JDK, the Android SDK, and the NDK. To run Rovar on a connected ARM64 device, use the following commands.

```sh
rustup target add aarch64-linux-android
solor doctor android -p rovar --bin rovar --locked --abi arm64-v8a
just run-android
```

If several devices are connected, pass a serial from `adb devices` to `just run-android`. Run `just build-android` to create a debug-signed APK in `dist/rovar-android/`. For an x86-64 emulator, install `x86_64-linux-android` with rustup and use `just build-android x86_64`.

## Desktop packages

Run `just build` to stage a release for the current platform in `dist/`. Use `just build all` for all formats, or select formats such as `just build tar.gz,deb` on Linux. Check the required tools with `solor doctor desktop -p rovar --bin rovar --locked --format all`.

| Platform | Command | Output |
| --- | --- | --- |
| Linux | `just build-linux` | Unpacked release with the executable, launcher, and icon |
| Linux | `just build-linux-all` | AppImage, tar.gz, RPM, DEB, and Arch packages |
| [macOS](packaging/macos/README.md) | `just build-macos` | Apple silicon app, ZIP, and DMG |
| [Windows](packaging/windows/README.md) | `just build-windows` | x64 installer and portable ZIP |

## Contributing

Issues and pull requests are welcome. You can report a bug, suggest a design improvement, or contribute code or documentation.

[File format](crates/rovar-format/FORMAT.md) · [MIT License](LICENSE)
