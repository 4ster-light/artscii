# Shared Crane build context for every per-system output.
#
# Instantiated once per system in `flake.nix` and passed through
# `perSystem._module.args.crane` so the package, check, and dev-shell modules
# can each pull the artifacts they need.
{
  inputs,
  pkgs,
  lib,
}:
let
  root = ../.;

  rustToolchain = pkgs.rust-bin.fromRustupToolchainFile (root + "/rust-toolchain.toml");
  craneLib = (inputs.crane.mkLib pkgs).overrideToolchain rustToolchain;

  # Package metadata comes from the manifests so the flake never needs touching
  # on a version bump. Shared fields live in `[workspace.package]` (crates
  # inherit them with `version.workspace = true`, which TOML loads as
  # `{ workspace = true; }`), so they are read from the workspace table instead
  # of the per-crate ones; only per-crate fields such as `description` and the
  # `[[bin]]` name come from the individual manifests.
  workspacePackage = (lib.importTOML (root + "/Cargo.toml")).workspace.package;
  cargoToml = lib.importTOML (root + "/crates/artscii-cli/Cargo.toml");
  webCargoToml = lib.importTOML (root + "/crates/artscii-web/Cargo.toml");
  cliPackage = cargoToml.package;
  webPackage = webCargoToml.package;
  # Trunk's wasm-bindgen-cli must version-match the wasm-bindgen crate pin
  # in the web manifest, so derive the nixpkgs attribute from that pin
  # rather than hand-syncing a versioned attribute. A missing attribute
  # means the pinned nixpkgs is behind: roll the nixpkgs input first or
  # hold the crate bump.
  wasmBindgenVersion = lib.removePrefix "=" webCargoToml.dependencies."wasm-bindgen";
  wasmBindgenCli = pkgs."wasm-bindgen-cli_${lib.replaceStrings [ "." ] [ "_" ] wasmBindgenVersion}";

  # The CLI crate builds a binary named `${binName}`, not the package name.
  binName = (builtins.head cargoToml.bin).name;
  # Every crate inherits these from `[workspace.package]`.
  inherit (workspacePackage) version repository;

  cliMeta = {
    inherit (cliPackage) description;
    homepage = repository;
    license = lib.licenses.gpl3Plus;
    mainProgram = binName;
    platforms = lib.platforms.unix;
  };

  webMeta = {
    inherit (webPackage) description;
    homepage = repository;
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.unix;
  };

  # Only the files cargo cares about, plus the assets the web build needs.
  # Avoids rebuilding the world when a README changes.
  webAssetPaths = map (asset: toString (root + "/${asset}")) [
    "crates/artscii-web/index.html"
    "crates/artscii-web/style.css"
  ];

  # Flake-only files must not affect the cargo build hash. craneLib's filter
  # keeps directories even when all of their contents are filtered out, which
  # would otherwise add an empty `nix/` tree to the cleaned sources.
  nixDir = toString (root + "/nix");
  ignoreNix = path: toString path != nixDir && !(lib.hasPrefix "${nixDir}/" (toString path));

  cargoSource = lib.cleanSourceWith {
    src = root;
    filter = path: type: craneLib.filterCargoSources path type && ignoreNix path;
  };

  webSource = lib.cleanSourceWith {
    src = root;
    filter =
      path: type:
      ignoreNix path
      && ((craneLib.filterCargoSources path type) || lib.elem (toString path) webAssetPaths);
  };

  nixSource = lib.cleanSourceWith {
    src = root;
    filter =
      path: type:
      let
        p = toString path;
      in
      p == toString (root + "/flake.nix")
      || p == nixDir
      || (lib.hasPrefix "${nixDir}/" p && (type == "directory" || lib.hasSuffix ".nix" p));
  };

  baseArgs = {
    strictDeps = true;
  };

  # Keep the WASM build free of native C dependencies (ffmpeg, alsa-lib,
  # libclang) so nixpkgs updates to those packages do not invalidate its cache.
  wasmCommonArgs = baseArgs // {
    src = webSource;
    CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
  };

  commonArgs =
    baseArgs
    // {
      src = cargoSource;
      nativeBuildInputs = with pkgs; [
        pkg-config
        libclang
      ];
      # ALSA is Linux-only; on macOS cpal uses the system CoreAudio.
      buildInputs = [ pkgs.ffmpeg ] ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.alsa-lib ];
      LIBCLANG_PATH = "${pkgs.libclang.lib}/lib";
    }
    // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
      BINDGEN_EXTRA_CLANG_ARGS = "-isystem ${pkgs.stdenv.cc.libc_dev}/include";
    };

  # Dependencies of every non-web workspace member, compiled once.
  cargoArtifacts = craneLib.buildDepsOnly (
    commonArgs
    // {
      pname = "${binName}-workspace-deps";
      inherit version;
      cargoExtraArgs = "--locked --workspace --exclude artscii-web";
    }
  );

  artscii = craneLib.buildPackage (
    commonArgs
    // {
      pname = binName;
      inherit version cargoArtifacts;
      cargoExtraArgs = "--locked -p ${cliPackage.name} --features video,audio";
      doCheck = false;
      meta = cliMeta;
    }
  );

  # Dependencies for the web crate, compiled for the wasm target.
  webCargoArtifacts = craneLib.buildDepsOnly (
    wasmCommonArgs
    // {
      pname = "${webPackage.name}-deps";
      inherit version;
      cargoExtraArgs = "--locked -p artscii-web";
      doCheck = false;
    }
  );

  # Host-target dependencies for running `artscii-web`'s pure-Rust unit tests.
  webHostCargoArtifacts = craneLib.buildDepsOnly (
    baseArgs
    // {
      src = webSource;
      pname = "${webPackage.name}-host-deps";
      inherit version;
      cargoExtraArgs = "--locked -p artscii-web";
    }
  );

  artscii-web = craneLib.buildTrunkPackage (
    wasmCommonArgs
    // {
      pname = webPackage.name;
      inherit version;
      cargoArtifacts = webCargoArtifacts;
      wasm-bindgen-cli = wasmBindgenCli;

      # The workspace root is a virtual manifest with no root package, so
      # Trunk has to be invoked from inside the web crate.
      buildPhaseCargoCommand = ''
        local profileArgs=""
        if [[ "$CARGO_PROFILE" == "release" ]]; then
          profileArgs="--release=true"
        fi
        ( cd crates/artscii-web && trunk build $profileArgs )
      '';
      installPhaseCommand = ''
        cp -r crates/artscii-web/dist $out
      '';

      meta = webMeta;
    }
  );
in
{
  inherit
    artscii
    artscii-web
    baseArgs
    binName
    cargoArtifacts
    cliPackage
    commonArgs
    craneLib
    nixSource
    version
    wasmBindgenCli
    wasmCommonArgs
    webCargoArtifacts
    webHostCargoArtifacts
    webPackage
    webSource
    ;
}
