{ ... }:
{
  perSystem =
    {
      crane,
      ...
    }:
    let
      inherit (crane)
        artscii
        artscii-web
        binName
        cargoArtifacts
        cliPackage
        commonArgs
        version
        wasmCommonArgs
        webCargoArtifacts
        webPackage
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
            inherit version;
            inherit cargoArtifacts;
            buildPhaseCargoCommand = "cargo check --profile release --locked -p ${cliPackage.name} --no-default-features --features video";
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
            inherit version;
            inherit cargoArtifacts;
            cargoExtraArgs = "--locked --workspace --exclude artscii-web";
            cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          }
        );

        test = crane.craneLib.cargoTest (
          commonArgs
          // {
            pname = "${binName}-test";
            inherit version;
            inherit cargoArtifacts;
            cargoExtraArgs = "--locked --workspace --exclude artscii-web";
          }
        );

        doc = crane.craneLib.cargoDoc (
          commonArgs
          // {
            pname = "${binName}-doc";
            inherit version;
            inherit cargoArtifacts;
            cargoExtraArgs = "--locked --workspace --exclude artscii-web";
            RUSTDOCFLAGS = "--deny warnings";
          }
        );

        # artscii-web is excluded above because it only builds for wasm, so it
        # gets its own clippy run on the wasm target plus a full Trunk build.
        web-clippy = crane.craneLib.cargoClippy (
          wasmCommonArgs
          // {
            pname = "${webPackage.name}-clippy";
            inherit version;
            cargoArtifacts = webCargoArtifacts;
            cargoExtraArgs = "--locked -p ${webPackage.name}";
            cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          }
        );

        web-build = artscii-web;
      };
    };
}
