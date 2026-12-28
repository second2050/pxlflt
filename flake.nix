{
  inputs = {
    naersk.url = "github:nix-community/naersk/master";
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, utils, naersk }:
    utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };
        naersk-lib = pkgs.callPackage naersk { };
        overrides = fromTOML (builtins.readFile ./rust-toolchain.toml);
      in
      {
        defaultPackage = naersk-lib.buildPackage ./.;
        devShell = with pkgs; mkShell {
          nativeBuildInputs = [ 
            pre-commit
            rustup
            rustPlatform.bindgenHook
          ];
          RUSTC_VERSION = overrides.toolchain.channel;
          shellHook = ''
            export PATH="''${CARGO_HOME:-~/.cargo}/bin":"$PATH"
            export PATH="''${RUSTUP_HOME:-~/.rustup}/toolchains/$RUSTC_VERSION-${stdenv.hostPlatform.rust.rustcTarget}/bin":"$PATH"
          '';
        };
      }
    );
}
