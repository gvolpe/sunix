# SUNix (Software Updates for Nix)

[![nix-badge](https://img.shields.io/static/v1?label=Built%20with&message=Nix&color=blue&style=flat&logo=nixos&link=https://nixos.org&labelColor=111212)](https://gvolpe.com)
[![rust-badge](https://img.shields.io/static/v1?label=Powered%20by&message=Rust&color=orange&style=flat&logo=rust&link=https://nixos.org&labelColor=111212)](https://gvolpe.com)
[![Build](https://github.com/gvolpe/sunix/actions/workflows/ci.yml/badge.svg)](https://github.com/gvolpe/sunix/actions/workflows/ci.yml)

A small GTK4 layer-shell popup for Wayland compositors that support `wlr-layer-shell`. It shows the expected changes before a NixOS or Home Manager switch is applied, using [dix](https://github.com/manic-systems/dix) under the hood. Build plans are also supported (`nix build --dry-run`) to avoid full builds.

https://github.com/user-attachments/assets/1b0a44e9-10f1-437d-b008-88946b9c50a1

## Install

Add the corresponding input to your Nix flake (recommended).

```nix
{
  inputs.sunix.url = "github:gvolpe/sunix";
}
```

And either use the provided Home Manager module:

```nix
modules = [ inputs.sunix.homeModules.default ];

{
  programs.sunix = {
    enable = true;
    settings = {
      dixBinary = "${pkgs.dix}/bin/dix";
      flakeDir = "$HOME/workspace/sxm-flake";
      homeFlake = "niri";
      nixosFlake = "aorus";
      styleCss = null;
      useDuxTheme = true;
      showDemo = false;
      enableBuildPlans = true;
    };
  };
}
```

Or use the package directly:

```nix
environment.systemPackages = [ inputs.sunix.packages.${system}.default ];
```

Alternatively, it can also be installed via `cargo install sunix` (if that's preferable for some reason).

Full reports require dix 3.0.0 or newer, available on `PATH` or configured via `dix_binary` (`settings.dixBinary` in Home Manager).

## Usage

SUNix can be fully used via the following keyboard shortcuts:

- `M`: build or show the Home Manager report.
- `N`: build or show the NixOS report.
- `Shift+M` / `Shift+N`: preview the Home Manager / NixOS build plan when `enable_build_plans=true`.
- `D`: show the bundled Demo report when `show_demo=true`.
- `Up` / `K`: scroll up in the active report or error output.
- `Down` / `J`: scroll down in the active report or error output.
- `E`: open the report export menu when a non-empty report is visible.
   + `Alt+P` / `Alt+M`: export the visible report as PDF or Markdown from the export menu.
- `Left` or `H`: go back from a report or error screen.
- `Esc`: close the popup.

Reports are cached during the same SUNix session, so reports aren't re-evaluated unless the program is restarted.

Build plans are disabled by default. Set `enable_build_plans=true` in `sunix.toml`, or `programs.sunix.settings.enableBuildPlans = true` in Home Manager, to reveal a **Build plan** button under each configuration and enable the plan shortcuts. This UI-only preview runs `nix build --dry-run` with the same nixpkgs override as the full report, showing derivations to build, paths to download, and download/unpacked size estimates. It includes build dependencies and omits paths already available locally; it is a quick option to avoid full builds. Plans are evaluated on each opening and can be refreshed. Use **Full report** to build the generation and view its package changes (or reopen its cached report).

### Headless backend

SUNix provides a versioned JSON/NDJSON API for QML dashboards and other process-based frontends, without initializing GTK or requiring a display:

```console
sunix backend info
sunix backend report --target home --format json
sunix backend report --target nixos --format ndjson
sunix backend plan --target home --format ndjson
sunix backend demo --format json
```

See the [backend API contract](docs/backend-api.md) for result schemas, progress events, error codes, cancellation, and fixtures. Reports build and compare generations; plans use a dry run. Neither activates a generation.

### Exports

SUNix reports can be exported as a PDF file or Markdown file. The latter is particularly useful to share on Pull Requests, e.g. https://github.com/gvolpe/nix-config/pull/334.

The SUNix cli can also format `dix diff --output=json` into markdown directly from stdin:

Null version names for unversioned paths are displayed as `unknown`.

```console
dix diff --output=json /path1 /path2 \
  | sunix --markdown-report "NixOS .#flake"
```

PDF reports are also supported by the cli:

```console
dix diff --output=json /path1 /path2 \
  | sunix --pdf-report "NixOS .#flake" > sunix-report.pdf
```

## Configuration

The configuration file lives under `$XDG_CONFIG_HOME/sunix/sunix.toml`, with the following fields being required:

```toml
flake_dir=$HOME/workspace/nix-config
home_flake=niri-hdmi
nixos_flake=aorus
```

By default, both Home Manager and NixOS builds run from `flake_dir`. If those configurations live in different flakes, override either directory with these optional fields:

```toml
home_flake_dir=$HOME/workspace/home-config
nixos_flake_dir=$HOME/workspace/nixos-config
```

### Nix Build

The Home Manager configuration is built via:

```console
nix build --print-out-paths --no-link --no-write-lock-file \
  --override-input nixpkgs "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst" \
  --refresh \
  .#homeConfigurations.<home_flake>.activationPackage
```

Whereas the NixOS configuration is built via:

```console
nix build --print-out-paths --no-link --no-write-lock-file \
  --override-input nixpkgs "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst" \
  --refresh \
  .#nixosConfigurations.<nixos_flake>.config.system.build.toplevel
```

Both builds refresh fetched inputs and override the configured `nixpkgs` input. These optional fields set the input name and replacement flake reference (shown with their defaults):

```toml
nixpkgs_input=nixpkgs
nixpkgs_url=https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst
nixpkgs_override=flake
```

Unset or empty values use the defaults. In the Home Manager module, configure these as `programs.sunix.settings.nixpkgsInput`, `programs.sunix.settings.nixpkgsUrl`, and `programs.sunix.settings.nixpkgsOverride`. Standard flakes keep using `--override-input`, including nested input paths such as `nix-config/nixpkgs`. An unmatched override is reported as an error.

#### Tack configurations

For a flake that loads nixpkgs through Tack, select `tack` mode. For example, when `sxm-flake` consumes a `nix-config` flake whose Tack pin is named `nixpkgs`:

```toml
nixpkgs_override=tack
nixpkgs_input=nix-config/nixpkgs
```

Or in Home Manager:

```nix
programs.sunix.settings = {
  nixpkgsOverride = "tack";
  nixpkgsInput = "nix-config/nixpkgs";
};
```

The final path component names the Tack pin; preceding components traverse ordinary flake inputs. For a Tack pin in the root flake, use `nixpkgs_input=nixpkgs`. Nested Tack dependency paths are not supported by this traversal.

The target flake must accept `tackOverrides` and pass it to its resolver:

```nix
outputs = args @ { self, ... }:
  let
    inputs = (import ./.tack) { overrides = args.tackOverrides or { }; };
  in {
    # Define outputs using inputs.nixpkgs, etc.
  };
```

SUNix fetches `nixpkgs_url` as a flake and re-evaluates the target's outputs with `tackOverrides.<pin>` set to that replacement, then re-evaluates its ancestor flakes with the updated input. This uses `nix build --impure --expr` for both reports and build plans. Missing flake inputs, Tack lock files, or pins produce an error. Neither mode edits `flake.lock` or Tack pins, and neither activates a generation. Existing inputs remain pinned; only the selected nixpkgs input is replaced. Restart SUNix after changing settings to clear cached reports.

### Diff

The diff with the current system state is computed via `dix`. If it's not installed in your system, you can set the `dix_binary` option in the configuration file directly, e.g.

```toml
dix_binary=/path/to/dix-3.0.0/bin/dix
```

So that the `dix` binary is only available to SUNix.

### Demo

Set `show_demo=true` to reveal a "Demo" button that renders the bundled `sample.json` report. Alternatively, you can also run `sunix --demo` which will ignore the configuration value.

### Style

SUNix uses the bundled `assets/style.css` layout. When available, it automatically
uses [dux-shell's generated GTK colors](https://duxlabs.dev/docs/dankmaterialshell/application-themes/)
(formerly DankMaterialShell / DMS) from
`$XDG_CONFIG_HOME/gtk-4.0/dank-colors.css`, falling back to
`~/.config/gtk-4.0/dank-colors.css` when `XDG_CONFIG_HOME` is unset.
Enable GTK palette generation in dux-shell's app theming settings first; SUNix
does not require changing your global GTK theme or importing the palette into
`gtk.css`.

Palette changes are picked up within two seconds while SUNix is open, including
light/dark switches. Missing, unreadable, or incomplete palettes fall back to the
bundled colors. Package success, warning, and changed colors retain SUNix's
semantic colors, with darker variants on light surfaces.

To keep the bundled colors, set:

```toml
use_dux_theme=false
```

In Home Manager, use `programs.sunix.settings.useDuxTheme = false`.

If you'd like to use a custom CSS file, set the following option:

```toml
style_css=/path/to/custom-style.css
```

**NOTE**: this should be a full replacement, so a good starting point would be to copy `assets/style.css` and make your own adjustments. Setting `style_css` takes precedence over dux-shell integration.

## Develop

The provided Nix devshell contains the necessary software to build this project.

```console
nix develop
cargo run
cargo fmt
cargo test
cargo clippy --all-targets --all-features
```

Additionally, it can be run directly via `nix run`.

## Waybar

SUNix can be easily integrated with Waybar, e.g.

```jsonc
"custom/sunix": {
  "format": " SUNix",
  "on-click": "pgrep -io 'sunix' | xargs kill || sunix",
  "tooltip-format": "Software Updates for Nix"
}
```

## Design Idea

This project started by following my curiosity after I've replaced `nvd --diff` by `dix`, then I thought I could automate this idea of "Software Updates" as it's common in other Linux distros.

You can achieve the same functionality directly in your terminal with these one-liners.

### NixOS

```console
nix build --print-out-paths --no-link \
  .#nixosConfigurations.<nixos_flake>.config.system.build.toplevel \
  | xargs dix diff /run/current-system/
```

The SUNix cli can also be used to get a Markdown report for Pull Requests:

```console
nix build --print-out-paths --no-link --refresh \
  --override-input nixpkgs "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst" \
  .#nixosConfigurations.<nixos_flake>.config.system.build.toplevel \
  | xargs dix diff --output json /run/current-system/ \
  | sunix --markdown-report "NixOS .#<nixos_flake>"
```

### Home Manager

```console
nix build --print-out-paths --no-link --refresh \
  --override-input nixpkgs "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst" \
  .#homeConfigurations.<home_flake>.activationPackage \
  | xargs -r dix diff --output json "$(readlink -f "${XDG_STATE_HOME:-$HOME/.local/state}/nix/profiles/home-manager")" \
  | sunix --markdown-report "Home Manager .#<home_flake>"
```

## DISCLAIMER
 
This project was assisted by AI tools, especially for *all the UI stuff I suck at*, but the actual logic was designed and reviewed by myself. This documentation has been written by hand as well, as I enjoy doing so.
