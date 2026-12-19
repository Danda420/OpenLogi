#!/usr/bin/env bash
# Replace the packaged OpenLogi in /usr/bin with this checkout's release
# build, and retire any user-local overrides in ~/.local.
#
# Run as your normal user (danda), NOT with sudo: the script uses sudo only
# for the writes to /usr and keeps the systemctl --user calls in your session.
set -euo pipefail

SRC="$(cd "$(dirname "$0")" && pwd)/target/release"

echo "== Stopping the local agent and app =="
systemctl --user stop openlogi-agent.service 2>/dev/null || true
pkill -x openlogi-deskto 2>/dev/null || true

echo "== Installing the patched binaries into /usr/bin (sudo will prompt) =="
sudo install -m 0755 \
    "$SRC/openlogi" \
    "$SRC/openlogi-agent" \
    "$SRC/openlogi-desktop" \
    "$SRC/openlogi-overlay" \
    /usr/bin/

echo "== Removing the user-local overrides =="
rm -f "$HOME/.config/systemd/user/openlogi-agent.service"
# The agent writes this one itself when the packaged unit names another
# executable; it must not shadow /usr/lib/systemd/user/openlogi-agent.service.
rm -f "$HOME/.local/share/systemd/user/openlogi-agent.service"
rm -f "$HOME/.local/share/applications/openlogi.desktop"
rm -f "$HOME/.local/bin/openlogi" \
      "$HOME/.local/bin/openlogi-agent" \
      "$HOME/.local/bin/openlogi-desktop" \
      "$HOME/.local/bin/openlogi-overlay"

echo "== Restarting the packaged unit against the new binaries =="
systemctl --user daemon-reload
systemctl --user enable --now openlogi-agent.service
sleep 1
systemctl --user is-active openlogi-agent.service
openlogi --version
