{
  description = "NewChar — macOS-style press-and-hold character picker for Wayland";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          newchar = pkgs.rustPlatform.buildRustPackage {
            pname = "newchar";
            version = "2.0.0";
            src = self;

            cargoLock.lockFile = ./Cargo.lock;

            nativeBuildInputs = with pkgs; [
              pkg-config
            ];

            buildInputs = with pkgs; [
              cairo
              pango
              glib
              wayland
              libxkbcommon
            ];

            meta = with pkgs.lib; {
              description = "macOS-style press-and-hold character picker for Wayland (zwp_input_method_v2)";
              homepage = "https://github.com/kakxem/NewChar";
              license = licenses.mit;
              platforms = platforms.linux;
              mainProgram = "newchar";
            };
          };
        in
        {
          default = newchar;
          inherit newchar;
        }
      );

      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ self.packages.${system}.default ];
            packages = with pkgs; [
              rustc
              cargo
              clippy
              rustfmt
            ];
          };
        }
      );

      homeManagerModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        let
          cfg = config.services.newchar;
          tomlFormat = pkgs.formats.toml { };
        in
        {
          options.services.newchar = {
            enable = lib.mkEnableOption "NewChar Wayland press-and-hold character picker";

            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
              description = "The newchar package to use.";
            };

            settings = lib.mkOption {
              type = tomlFormat.type;
              default = { };
              description = "Configuration written to ~/.config/newchar/config.toml.";
            };
          };

          config = lib.mkIf cfg.enable {
            home.packages = [ cfg.package ];

            xdg.configFile."newchar/config.toml" = lib.mkIf (cfg.settings != { }) {
              source = tomlFormat.generate "newchar-config.toml" cfg.settings;
            };

            systemd.user.services.newchar = {
              Unit = {
                Description = "NewChar Wayland press-and-hold character picker";
                PartOf = [ "graphical-session.target" ];
                After = [ "graphical-session.target" ];
              };

              Service = {
                ExecStart = lib.getExe cfg.package;
                Restart = "on-failure";
                RestartSec = 2;
              };

              Install = {
                WantedBy = [ "graphical-session.target" ];
              };
            };
          };
        };
    };
}
