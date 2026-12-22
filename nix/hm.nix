{ self }:

{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.sunix;
  settings = cfg.settings;

  tomlSettings = lib.filterAttrs (_: value: value != null) {
    flake_dir = settings.flakeDir;
    home_flake_dir = settings.homeFlakeDir;
    nixos_flake_dir = settings.nixosFlakeDir;
    home_flake = settings.homeFlake;
    nixos_flake = settings.nixosFlake;
    nixpkgs_input = settings.nixpkgsInput;
    nixpkgs_url = settings.nixpkgsUrl;
    nixpkgs_override = settings.nixpkgsOverride;
    dix_binary = settings.dixBinary;
    style_css = settings.styleCss;
    use_dux_theme = settings.useDuxTheme;
    show_demo = settings.showDemo;
    enable_build_plans = settings.enableBuildPlans;
  };
in
{
  options.programs.sunix = {
    enable = lib.mkEnableOption "SUNix (Software Updates for Nix)";

    package = lib.mkOption {
      type = lib.types.nullOr lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "sunix.packages.<system>.default";
      description = "The SUNix package to install.";
    };

    settings = {
      flakeDir = lib.mkOption {
        type = lib.types.str;
        example = "$HOME/workspace/nix-config";
        description = "Default flake directory for Home Manager and NixOS configurations.";
      };

      homeFlakeDir = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "$HOME/workspace/home-config";
        description = ''
          Flake directory for the Home Manager configuration. Falls back to
          settings.flakeDir.
        '';
      };

      nixosFlakeDir = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "$HOME/workspace/nixos-config";
        description = ''
          Flake directory for the NixOS configuration. Falls back to
          settings.flakeDir.
        '';
      };

      homeFlake = lib.mkOption {
        type = lib.types.str;
        example = "niri-hdmi";
        description = "Home Manager flake output name.";
      };

      nixosFlake = lib.mkOption {
        type = lib.types.str;
        example = "aorus";
        description = "NixOS flake output name.";
      };

      nixpkgsInput = lib.mkOption {
        type = lib.types.str;
        default = "nixpkgs";
        example = "nixpkgs-unstable";
        description = "Input path to override for Home Manager and NixOS builds. In Tack mode, the last component names a Tack pin; preceding components traverse ordinary flake inputs.";
      };

      nixpkgsOverride = lib.mkOption {
        type = lib.types.enum [ "flake" "tack" ];
        default = "flake";
        description = ''
          Override nixpkgs using standard flake inputs or by re-evaluating the
          selected flake outputs with tackOverrides. Tack mode requires the
          target flake to forward tackOverrides to its .tack resolver.
        '';
      };

      nixpkgsUrl = lib.mkOption {
        type = lib.types.str;
        default = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst";
        example = "github:NixOS/nixpkgs/nixos-unstable";
        description = "Flake reference used to override the nixpkgs input when building reports.";
      };

      dixBinary = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "\${pkgs.dix}/bin/dix";
        description = "Path to the dix executable (version 3.0.0 or newer). When unset, SUNix uses dix from PATH.";
      };

      styleCss = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "$HOME/.config/sunix/style.css";
        description = ''
          Path to a custom GTK CSS file to use instead of SUNix's bundled
          stylesheet.
        '';
      };

      useDuxTheme = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Use dux-shell's generated GTK palette when available, following palette
          changes while SUNix is open. Ignored when settings.styleCss is set.
        '';
      };

      enableBuildPlans = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Whether to enable build plan buttons and keyboard shortcuts in the UI.";
      };

      showDemo = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Whether to show the bundled demo report button and shortcut.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = settings.flakeDir != "";
        message = "programs.sunix.settings.flakeDir must not be empty.";
      }
      {
        assertion = settings.homeFlakeDir == null || settings.homeFlakeDir != "";
        message = "programs.sunix.settings.homeFlakeDir must not be empty when set.";
      }
      {
        assertion = settings.nixosFlakeDir == null || settings.nixosFlakeDir != "";
        message = "programs.sunix.settings.nixosFlakeDir must not be empty when set.";
      }
      {
        assertion = settings.homeFlake != "";
        message = "programs.sunix.settings.homeFlake must not be empty.";
      }
      {
        assertion = settings.nixosFlake != "";
        message = "programs.sunix.settings.nixosFlake must not be empty.";
      }
      {
        assertion = settings.nixpkgsInput != "";
        message = "programs.sunix.settings.nixpkgsInput must not be empty.";
      }
      {
        assertion = settings.nixpkgsUrl != "";
        message = "programs.sunix.settings.nixpkgsUrl must not be empty.";
      }
      {
        assertion = settings.dixBinary == null || settings.dixBinary != "";
        message = "programs.sunix.settings.dixBinary must not be empty when set.";
      }
      {
        assertion = settings.styleCss == null || settings.styleCss != "";
        message = "programs.sunix.settings.styleCss must not be empty when set.";
      }
    ];

    home.packages = lib.optional (cfg.package != null) cfg.package;

    xdg.configFile."sunix/sunix.toml".source =
      (pkgs.formats.toml { }).generate "sunix.toml" tomlSettings;
  };
}
