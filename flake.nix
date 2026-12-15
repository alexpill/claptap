{
  description = "claptap: a typing test for the terminal";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAll (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "claptap";
          version = (pkgs.lib.importTOML ./Cargo.toml).package.version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.makeWrapper ];
          # `claptap gutenberg` downloads through curl; the system's own curl still wins.
          postInstall = ''
            wrapProgram $out/bin/claptap --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.curl ]}
          '';
          meta = {
            description = "A typing test for the terminal, with stats and graphs";
            homepage = "https://github.com/alexpill/claptap";
            license = with pkgs.lib.licenses; [ mit cc-by-sa-40 ];
            mainProgram = "claptap";
          };
        };
      });

      overlays.default = final: _prev: { claptap = self.packages.${final.system}.default; };

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.system}.default ];
          packages = with pkgs; [
            clippy
            rustfmt
            rust-analyzer
          ];
        };
      });

      formatter = forAll (pkgs: pkgs.nixfmt-rfc-style);
    };
}
