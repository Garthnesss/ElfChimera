#!/usr/bin/env bash
# Build ElfChimera.clap and ElfChimera.vst3 for Linux (x86_64) into target/bundled: the same .so in both.
# Its editor is the page in a web browser (docs/plugin.md, "Linux").
#
#   crates/chimera-plugin/linux/build.sh [--install] [--package]
#   --install  copy into ~/.clap and ~/.vst3
#   --package  both, with the licences and a how-to, as a ElfChimera folder in
#              out/release/ElfChimera-linux.tar.gz (../release.ts adds the manifest)
set -euo pipefail
cd "$(dirname "$0")/../../.."

# The page the editor serves is embedded by build.rs, so it has to exist first.
bun install --frozen-lockfile
bun run build
cargo build -p chimera-plugin --profile plugin

out=target/bundled
rm -rf "$out"
mkdir -p "$out/ElfChimera.vst3/Contents/x86_64-linux" "$out/ElfChimera.vst3/Contents/Resources"
bun tools/third-party-notices.ts > "$out/THIRD-PARTY-LICENSES.txt"
cp LICENSE "$out/"
cp target/plugin/libchimera_plugin.so "$out/ElfChimera.clap"
cp target/plugin/libchimera_plugin.so "$out/ElfChimera.vst3/Contents/x86_64-linux/ElfChimera.so"
cp LICENSE "$out/THIRD-PARTY-LICENSES.txt" "$out/ElfChimera.vst3/Contents/Resources/"

for arg in "$@"; do
  case "$arg" in
    --install)
      mkdir -p "$HOME/.clap" "$HOME/.vst3"
      rm -rf "$HOME/.vst3/ElfChimera.vst3"
      cp "$out/ElfChimera.clap" "$HOME/.clap/"
      cp -R "$out/ElfChimera.vst3" "$HOME/.vst3/"
      echo "installed into ~/.clap and ~/.vst3"
      ;;
    --package)
      version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
      pkg=$(mktemp -d)
      mkdir "$pkg/ElfChimera"
      cp -R "$out/ElfChimera.clap" "$out/ElfChimera.vst3" "$out/LICENSE" "$out/THIRD-PARTY-LICENSES.txt" "$pkg/ElfChimera/"
      cat > "$pkg/ElfChimera/How to install.txt" <<EOF
ElfChimera $version, a voice instrument: CLAP and VST3 for Linux (x86_64, glibc 2.35 or later).

Copy each plugin into its folder:

  ElfChimera.clap  ~/.clap
  ElfChimera.vst3  ~/.vst3

Then rescan plugins in your DAW and put ElfChimera on an instrument track. Its editor opens in your web
browser.

Or in a terminal, without this download:  curl -fsSL https://raw.githubusercontent.com/Garthnesss/ElfChimera/main/public/install.sh | sh

More: https://github.com/Garthnesss/ElfChimera/releases
EOF
      mkdir -p out/release
      tar -czf out/release/ElfChimera-linux.tar.gz -C "$pkg" ElfChimera
      rm -rf "$pkg"
      ;;
  esac
done
