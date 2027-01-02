# macOS packaging / macOS 打包

## Build

Use an Apple silicon Mac with Rust, just and Xcode Command Line Tools. Run `just install-solor` from the repository root to install the matching Solor CLI.

```sh
# Build release and produce all three formats.
just build-macos

# Build only a DMG.
just build-macos-dmg
```

`build-macos` builds all three formats. Use `build-macos-app`, `build-macos-zip`, or `build-macos-dmg` for a single format.
Solor applies an ad hoc signature to the application and writes the selected release formats to `dist/`.
