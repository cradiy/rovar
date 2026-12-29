# Rovar

English | [简体中文](README.zh-CN.md)

Rovar is a UI design and prototyping tool built with Rust and [Solor](https://github.com/cradiy/solor). Design on a canvas, turn screens into interactive prototypes, and export your work as PNG or SVG. On desktop, an AI agent can edit the same layers you work with by hand.

Rovar runs on Linux (Wayland), macOS, Windows, and the Web. The interface is available in English and Simplified Chinese. You can work locally or connect to a self-hosted server for personal and team workspaces.

**Solor is the default for both desktop and Web.** The [previous GPUI editor](crates/rovar-gpui) is kept for reference and is no longer maintained.

![Forma analytics dashboard](docs/screenshots/analytics.png)

<details>
<summary>More designs made with Rovar</summary>

![Still music player](docs/screenshots/music.png)

![Sora interface components](docs/screenshots/components.png)

</details>

## Run the desktop editor

Install stable Rust and the [system dependencies for your platform](.github/actions/setup-rust/action.yml). Run the following command from the repository root.

```sh
cargo run --locked -p rovar
```

With Nix flakes, use `nix run .#rovar` to launch the editor or `nix develop` to enter the development shell. The flake supports Linux (x86-64 and ARM64) and Apple silicon Macs.

## Features

- **Canvas and layout** — Organize frames and layers across pages. Use snapping, distance measurements, alignment, auto layout, grids, and responsive constraints.
- **Vectors and media** — Draw Bézier paths, combine shapes with Boolean operations, and clip artwork with masks. Import SVGs as assets or convert supported shapes into editable paths. Crop images and play audio and video.
- **Text and appearance** — Format or highlight selected text. Layer fills and strokes, edit gradient stops on the canvas, and apply blend modes, shadows, glow, and layer or background blur.
- **Components and styles** — Reuse components and color styles across documents. Switch component variants while keeping matching instance overrides.
- **Prototypes** — Trigger several actions with one click or hover. Open overlays, switch variants, change properties, and control media. Build nested scrolling areas with fixed layers and animate transitions with adjustable timing and easing.
- **Files and sync** — Export editable `.rovar` documents or save selections as PNG or SVG. Connect to a self-hosted server to sync documents and libraries and compare conflicting versions.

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

## Web

The Web editor is experimental. Open it over HTTPS or localhost, preferably in a browser with WebGPU. Use one browser tab per Rovar site. You can open multiple documents inside that tab.

For Web builds, install [just](https://github.com/casey/just) and [Nushell](https://www.nushell.sh/). Run these commands in Nushell from the repository root to install the Solor CLI at the revision used by Rovar and check the Web toolchain.

```nu
rustup target add wasm32-unknown-unknown
let solor = (open Cargo.toml).workspace.dependencies.solor
cargo install --locked --git $solor.git --rev $solor.rev cargo-solor --bin solor
solor doctor web -p rovar --locked
```

If `wasm-bindgen` is missing or its version differs from `Cargo.lock`, run the install command printed by `solor doctor`.

| Command | Result |
| --- | --- |
| `just serve` | Start the local Web editor at the URL printed in the terminal. Documents stay in this browser. |
| `just build-web` | Build the standalone site in `dist/rovar-web/` with browser storage. |
| `just build-server` | Build Rovar Server with the Web editor embedded. See [server setup](crates/rovar-server/README.md) for PostgreSQL, accounts, and deployment. |

For the local Web editor, export a `.rovar` copy before clearing site data or switching browsers.

## Desktop packages

With just and Nushell installed, run `just` to list all recipes. Packages are written to `dist/`.

| Platform | Command | Output |
| --- | --- | --- |
| Linux | `just build-linux` | Release binary in Cargo's target directory |
| Linux | `just build-linux-all` | AppImage, tar.gz, RPM, DEB, and Arch packages |
| [macOS](packaging/macos/README.md) | `just build-macos` | Apple silicon app, ZIP, and DMG |
| [Windows](packaging/windows/README.md) | `just build-windows` | x64 installer and portable ZIP |

## Contributing

Issues and pull requests are welcome. You can report a bug, suggest a design improvement, or contribute code or documentation.

[File format](crates/rovar-format/FORMAT.md) · [MIT License](LICENSE)
