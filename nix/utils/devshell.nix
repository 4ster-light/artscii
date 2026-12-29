_: {
  perSystem =
    {
      pkgs,
      config,
      crane,
      ...
    }:
    let
      inherit (crane) artscii wasmBindgenCli;
    in
    {
      devShells.default = crane.craneLib.devShell {
        inherit (config) checks;
        inputsFrom = [ artscii ];
        packages = with pkgs; [
          trunk
          wasmBindgenCli
          lld
          cargo-binstall
          cargo-watch
          cargo-deny
          cargo-audit
          cargo-nextest
          just
          wrangler
          nixfmt
          statix
          deadnix
          actionlint
          markdownlint-cli2
        ];
        LIBCLANG_PATH = "${pkgs.libclang.lib}/lib";
      };
    };
}
