#!/usr/bin/env bash
# Read-only check. Installs nothing, changes nothing.
check() {
if command -v "$1" >/dev/null 2>&1; then
echo "OK      $1: $("$1" --version 2>&1 | head -n 1)"
else
echo "MISSING $1"
fi
}
if command -v sw_vers >/dev/null 2>&1; then echo "macOS $(sw_vers -productVersion)"; fi
if xcode-select -p >/dev/null 2>&1; then echo "OK      Xcode tools: $(xcode-select -p)"; else echo "MISSING Xcode Command Line Tools"; fi
check git
check rustc
check cargo
check node
check npm
echo "Disk:"
df -h / | tail -n 1
