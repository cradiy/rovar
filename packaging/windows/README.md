# Windows packaging / Windows 打包

## Build

Use x64 Windows with the MSVC Rust toolchain, Visual Studio C++ Build Tools, the Windows SDK and just. Run `just install-solor` from the repository root. The installer requires [Inno Setup 6.3 or later](https://jrsoftware.org/isdl.php). Set `ISCC` to the path of `ISCC.exe` if Solor cannot find it.

```powershell
just build-windows        # Installer and portable ZIP / 安装包和免安装 ZIP
just build-windows-setup  # Installer only / 仅安装包
just build-windows-zip    # ZIP only / 仅 ZIP
```

Solor writes release packages to `dist/`. To choose a different output directory, run `solor build windows -p rovar --bin rovar --locked --format all --out-dir packages`.
