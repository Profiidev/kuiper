{
  description = "Kuiper";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    nix-filter.url = "github:numtide/nix-filter";
  };

  outputs =
    {
      nixpkgs,
      flake-utils,
      nix-filter,
      ...
    }:
    let
      mkKuiper =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "kuiper";
          version = "0.1.2";

          # Only the CLI, the other workspace members are needed for their manifests
          src = nix-filter {
            root = ./.;
            include = [
              (nix-filter.lib.inDirectory "cli")
              "backend/Cargo.toml"
              "backend/entity/Cargo.toml"
              "backend/migration/Cargo.toml"
              "Cargo.toml"
              "Cargo.lock"
            ];
          };

          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.rustPlatform.bindgenHook
          ];

          buildInputs = [ pkgs.aws-lc ];

          buildAndTestSubdir = "cli";
          # reqwest refuses to build a client without CA certificates, the sandbox has none
          nativeCheckInputs = [ pkgs.cacert ];

          cargoHash = "sha256-HQjcvMC/o6EnvvgsZ02W0HVXREe4xM6+B+TUZvNTzuI=";

          meta = {
            description = "A CLI to push images to Kuiper and deploy them as apps";
            mainProgram = "kuiper";
          };
        };
    in
    (flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
      in
      {
        packages.default = mkKuiper pkgs;
      }
    ))
    // {
      overlays.default = final: _: {
        kuiper = mkKuiper final;
      };
    };
}
