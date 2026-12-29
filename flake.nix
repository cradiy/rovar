{
  description = "Rovar design editor";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs =
    { nixpkgs, crane, flake-utils , ...}:
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ] (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        lib = pkgs.lib;
        craneLib = crane.mkLib pkgs;
        src = lib.cleanSourceWith {
          src = craneLib.path ./.;
          filter =
            path: type:
            let
              sourcePath = toString path;
            in
            craneLib.filterCargoSources path type
            || lib.hasInfix "/assets" sourcePath
            || lib.hasInfix "/crates/rovar-i18n/locales" sourcePath
            || lib.hasInfix "/skills" sourcePath
            || lib.hasSuffix ".wgsl" sourcePath;
        };
        runtimeLibs = with pkgs; lib.optionals stdenv.hostPlatform.isLinux [
          wayland
          vulkan-loader
        ];
        wrapLinux = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
          wrapProgram "$out/bin/rovar" \
            --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath runtimeLibs}" \
        '';
        commonArgs = {
          inherit src;
          pname = "rovar";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
          strictDeps = true;
          nativeBuildInputs = with pkgs; [ pkg-config makeWrapper ]
            ++ lib.optionals stdenv.hostPlatform.isDarwin [ apple-sdk_26 ];
          buildInputs = with pkgs; lib.optionals stdenv.hostPlatform.isLinux [
            dbus
            wayland
            fontconfig
            freetype
            libxkbcommon
            gst_all_1.gstreamer
            gst_all_1.gst-plugins-base
            gst_all_1.gst-plugins-good
            gst_all_1.gst-plugins-bad
            gst_all_1.gst-libav
            alsa-lib
          ];
        };
        cargoArtifacts = craneLib.buildDepsOnly commonArgs;
        rovar = craneLib.buildPackage (commonArgs // {
          inherit cargoArtifacts;
          cargoExtraArgs = "-p rovar";
	  doCheck = false;
          postFixup = wrapLinux;
          meta = with lib; {
            description = "A canvas-first design editor";
            license = licenses.mit;
            mainProgram = "rovar";
            platforms = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
          };
        });
      in
      {
        packages = {
          default = rovar;
          inherit rovar;
        };
        devShells.default = pkgs.mkShell {
          inputsFrom = [ rovar ];
          packages = with pkgs; [ cargo rustc rustfmt clippy rust-analyzer just nushell ];
        };
      }
    );
}
