#!/usr/bin/env bash
# Builds dist/agentctx-linux-amd64.deb. Run from the repository root.
# The minimum glibc is that of the build machine, so build on the oldest supported Ubuntu.
set -euo pipefail
version="${1:?usage: build-deb.sh <version>}"

cargo build --release --locked
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
chmod 755 "$stage"
mkdir -p dist
install -Dm755 -s -t "$stage/usr/bin" target/release/agentctx target/release/agentctx-gui
install -Dm644 -t "$stage/usr/share/applications" packaging/linux/agentctx.desktop
install -Dm644 assets/icon.png "$stage/usr/share/icons/hicolor/256x256/apps/agentctx.png"

glibc="$(objdump -T "$stage"/usr/bin/* | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1 | cut -d_ -f2)"
mkdir "$stage/DEBIAN"
# The graphics libraries are loaded at run time, so they must be listed by hand.
cat > "$stage/DEBIAN/control" <<EOF
Package: agentctx
Version: $version
Architecture: amd64
Maintainer: AgentCTX <noreply@github.com>
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Depends: libc6 (>= $glibc), libgcc-s1, libgl1, libegl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libwayland-egl1
Recommends: git, xdg-desktop-portal, fonts-dejavu-core
Section: devel
Priority: optional
Description: Move AI coding sessions between agents
 Export, convert, encrypt and sync chat sessions and project settings
 between Antigravity, Claude Code and OpenAI Codex.
EOF
dpkg-deb --root-owner-group --build "$stage" dist/agentctx-linux-amd64.deb
