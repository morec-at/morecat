{
  description = "morecat development environment";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/cf5e76507c6e23b59f7e0ffcc7baa2a39ddd8442";

  outputs = { nixpkgs, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
    in {
      devShells = nixpkgs.lib.genAttrs systems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          firestoreJar = pkgs.fetchurl {
            url = "https://storage.googleapis.com/firebase-preview-drop/emulator/cloud-firestore-emulator-v1.21.0.jar";
            hash = "sha256-w9NoConZRqkKAnNl6hTCbGRyoWK8838Jm7sevWbSXo4=";
          };
          firestoreEmulator = pkgs.writeShellScriptBin "firestore-emulator" ''
            exec ${pkgs.jdk25}/bin/java -jar ${firestoreJar} "$@"
          '';
        in {
          default = pkgs.mkShell {
            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

            packages = [
              pkgs.rustc
              pkgs.cargo
              pkgs.rustfmt
              pkgs.clippy
              pkgs.rust-analyzer
              pkgs.pkg-config
              pkgs.openssl
              pkgs.nodejs_24
              pkgs.pnpm
              (pkgs.python3.withPackages (ps: [ ps.pyyaml ]))
              pkgs.actionlint
              pkgs.jdk25
              firestoreEmulator
              pkgs.postgresql_17
              (pkgs.sbt.override { jre = pkgs.jdk25; })
            ];
          };
        });
    };
}
