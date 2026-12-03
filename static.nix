{
  lib,
  pkgs,
  ...
}:

# Built by CI, not by consumers: the resulting binary is published as the
# release asset that package.nix fetches. pkgsStatic gives a static musl
# binary with no /nix/store references.
let
  data = builtins.fromJSON (builtins.readFile ./version.json);
in
pkgs.pkgsStatic.rustPlatform.buildRustPackage {
  pname = "gh-status";
  version = data.version;

  src = lib.cleanSourceWith {
    src = ./.;
    filter = path: _: baseNameOf path != "target";
  };
  cargoLock.lockFile = ./Cargo.lock;

  doCheck = false;

  meta = with lib; {
    description = "TUI for the latest GitHub Actions status of every repository";
    homepage = "https://github.com/atomic-235/gh-status-flake";
    license = licenses.mit;
    platforms = [ "x86_64-linux" ];
    mainProgram = "gh-status";
  };
}
