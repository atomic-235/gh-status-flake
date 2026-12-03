{
  lib,
  stdenvNoCC,
  fetchurl,
  makeWrapper,
  xdg-utils,
}:

let
  data = builtins.fromJSON (builtins.readFile ./version.json);
  system = stdenvNoCC.hostPlatform.system;

  asset =
    {
      x86_64-linux = "gh-status-linux-x86_64";
    }
    .${system} or (throw "gh-status: unsupported system ${system}");
in
stdenvNoCC.mkDerivation {
  pname = "gh-status";
  version = data.version;

  src = fetchurl {
    url = "https://github.com/atomic-235/gh-status-flake/releases/download/v${data.version}/${asset}";
    hash = data.assets.${system};
  };

  dontUnpack = true;
  nativeBuildInputs = [ makeWrapper ];

  installPhase = ''
    runHook preInstall
    install -Dm755 "$src" "$out/bin/gh-status"
    wrapProgram $out/bin/gh-status \
      --prefix PATH : ${lib.makeBinPath [ xdg-utils ]}
    runHook postInstall
  '';

  meta = with lib; {
    description = "TUI for the latest GitHub Actions status of every repository";
    homepage = "https://github.com/atomic-235/gh-status-flake";
    license = licenses.mit;
    platforms = [ "x86_64-linux" ];
    mainProgram = "gh-status";
  };
}
