{
  description = "Cranky, a modular Wayland bar for Hyprland";

  # flake.lock is the pin for every tool below: the only version written here
  # is the tag of jaoppb/tools. `just flake-update` moves the lock, in a pull
  # request of its own.
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    tools = {
      url = "github:jaoppb/tools/v0.7.1";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      tools,
    }:
    let
      forEachSystem =
        f:
        nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );

      # The toolchain rust-toolchain.toml names, so rustup users and the flake
      # move together. cargo-llvm-cov needs the LLVM tools, which only the
      # flake adds: a rustup user who never measures coverage does not
      # download them.
      toolchainFor =
        pkgs:
        (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml).override (old: {
          extensions = (old.extensions or [ ]) ++ [ "llvm-tools-preview" ];
        });
    in
    {
      packages = forEachSystem (
        pkgs:
        let
          toolchain = toolchainFor pkgs;
          manifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);
          # The workspace root has no package, so the description is the binary package's.
          app = builtins.fromTOML (builtins.readFile ./crates/app/Cargo.toml);
        in
        {
          default =
            (pkgs.makeRustPlatform {
              cargo = toolchain;
              rustc = toolchain;
            }).buildRustPackage
              {
                pname = "cranky";
                inherit (manifest.workspace.package) version;
                src = self;
                cargoLock.lockFile = ./Cargo.lock;
                nativeBuildInputs = [ pkgs.pkg-config ];
                # aws-lc: the TLS provider of `ui.image` https sources (ureq on rustls); nixpkgs
                # makes aws-lc-sys link its system copy.
                buildInputs = [
                  pkgs.libxkbcommon
                  pkgs.aws-lc
                ];
                # The gate runs every test inside the devShell; the build
                # sandbox has no session bus and no compositor for them.
                doCheck = false;
                meta = {
                  inherit (app.package) description;
                  homepage = manifest.workspace.package.repository;
                  license = pkgs.lib.licenses.mit;
                  mainProgram = "cranky";
                  platforms = pkgs.lib.platforms.linux;
                };
              };
        }
      );

      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = [
            (toolchainFor pkgs)
            tools.packages.${pkgs.stdenv.hostPlatform.system}.default
            # `tools` reads and writes GitHub through the gh CLI.
            pkgs.gh
            pkgs.pkg-config
            pkgs.just
            pkgs.lefthook
            # The golden references are in Git LFS.
            pkgs.git-lfs
            pkgs.cargo-deny
            pkgs.cargo-llvm-cov
            pkgs.actionlint
            pkgs.shellcheck
            # The rustc wrapper below: one compile cache shared by every
            # worktree, which each has a target/ of its own.
            pkgs.sccache
            # genhtml, for `just coverage`.
            pkgs.lcov
            # The integration tests start their own D-Bus daemon and a
            # headless sway, and take screenshots with grim.
            pkgs.dbus
            pkgs.sway
            pkgs.grim
            # `just record-profile`.
            pkgs.samply
            # `just analyze-profile` and scripts/lint-loc.sh.
            pkgs.python3
          ];
          # The only system library the build links against.
          buildInputs = [ pkgs.libxkbcommon ];
          # Checked by the Justfile's `_devshell` guard: recipes run only here.
          CRANKY_DEVSHELL = "1";
          # The one font the tests that draw text may use, pinned by flake.lock
          # like every tool here, so their output is the same on every machine.
          CRANKY_GOLDEN_FONT_DIR = "${pkgs.nerd-fonts.martian-mono}/share/fonts/truetype/NerdFonts/MartianMono";
          # A proportional font, whose bold is wider than its normal weight,
          # for the tests of `font-weight`.
          CRANKY_PROPORTIONAL_FONT_DIR = "${pkgs.dejavu_fonts}/share/fonts/truetype";
          # Every cargo build, test and clippy run goes through sccache, whose
          # cache directory is its default, ~/.cache/sccache. A caller that
          # sets RUSTC_WRAPPER first, even to nothing, keeps its own value: CI
          # uses that to choose its cache.
          shellHook = ''
            export RUSTC_WRAPPER="''${RUSTC_WRAPPER-sccache}"
          '';
        };
      });
    };
}
