{ ... }:
{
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
        checks = config.checks;
        inputsFrom = [ artscii ];
        packages = with pkgs; [
          trunk
          wasmBindgenCli
          lld
          cargo-binstall
          wrangler
          actionlint
        ];
        LIBCLANG_PATH = "${pkgs.libclang.lib}/lib";
      };
    };
}
