_: {
  perSystem =
    {
      pkgs,
      crane,
      ...
    }:
    let
      inherit (crane)
        artscii
        artscii-web
        baseArgs
        binName
        cargoArtifacts
        cliPackage
        commonArgs
        nixSource
        version
        wasmCommonArgs
        webCargoArtifacts
        webHostCargoArtifacts
        webPackage
        webSource
        ;
    in
    {
      # Every check here is built by `nix flake check`, so CI and the local
      # workflow can never drift apart.
      checks = {
        # Building the CLI is itself a check: it also exercises the release
        # build (video and audio features included).
        inherit artscii;

        # Catch feature-gating regressions for headless/static-ffmpeg builds
        # that disable `audio` (cpal/ALSA).
        cli-no-audio = crane.craneLib.mkCargoDerivation (
          commonArgs
          // {
            pname = "${binName}-no-audio-check";
            inherit version cargoArtifacts;
            buildPhaseCargoCommand = "cargo check --profile release --locked -p ${cliPackage.name} --no-default-features --features video";
            doInstallCargoArtifacts = false;
          }
        );

        # Catch feature-gating regressions for image-only CLI builds (no FFmpeg/ALSA).
        cli-image-only = crane.craneLib.mkCargoDerivation (
          commonArgs
          // {
            pname = "${binName}-image-only-check";
            inherit version cargoArtifacts;
            buildPhaseCargoCommand = "cargo check --profile release --locked -p ${cliPackage.name} --no-default-features";
            doInstallCargoArtifacts = false;
          }
        );

        fmt = crane.craneLib.cargoFmt {
          pname = "${binName}-fmt";
          inherit version;
          inherit (commonArgs) src;
        };

        clippy = crane.craneLib.cargoClippy (
          commonArgs
          // {
            pname = "${binName}-clippy";
            inherit version cargoArtifacts;
            cargoExtraArgs = "--locked --workspace --exclude artscii-web";
            cargoClippyExtraArgs = "--all-targets -- -D warnings";
          }
        );

        test = crane.craneLib.cargoTest (
          commonArgs
          // {
            pname = "${binName}-test";
            inherit version cargoArtifacts;
            cargoExtraArgs = "--locked --workspace --exclude artscii-web";
          }
        );

        doc = crane.craneLib.cargoDoc (
          commonArgs
          // {
            pname = "${binName}-doc";
            inherit version cargoArtifacts;
            # craneLib.cargoDoc already appends `--no-deps` via `cargoDocExtraArgs`.
            cargoExtraArgs = "--locked --workspace --exclude artscii-web";
            RUSTDOCFLAGS = "-D warnings";
          }
        );

        # artscii-web is excluded above because its release target is wasm, so it
        # gets its own wasm clippy check, pure-Rust host unit tests, and full Trunk build.
        web-clippy = crane.craneLib.cargoClippy (
          wasmCommonArgs
          // {
            pname = "${webPackage.name}-clippy";
            inherit version;
            cargoArtifacts = webCargoArtifacts;
            cargoExtraArgs = "--locked -p ${webPackage.name}";
            cargoClippyExtraArgs = "--all-targets -- -D warnings";
          }
        );

        web-test = crane.craneLib.cargoTest (
          baseArgs
          // {
            src = webSource;
            pname = "${webPackage.name}-test";
            inherit version;
            cargoArtifacts = webHostCargoArtifacts;
            cargoExtraArgs = "--locked -p ${webPackage.name}";
          }
        );

        web-build = artscii-web;

        # Offline-safe Nix formatting and static analysis inside `nix flake check`.
        nix-lint =
          pkgs.runCommand "${binName}-nix-lint"
            {
              nativeBuildInputs = with pkgs; [
                nixfmt
                statix
                deadnix
              ];
            }
            ''
              cd ${nixSource}
              nixfmt --check flake.nix $(find nix -name '*.nix' | sort)
              statix check .
              deadnix --fail flake.nix nix
              touch $out
            '';
      };
    };
}
