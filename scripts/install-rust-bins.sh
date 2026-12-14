#!/bin/sh
# install-rust-bins.sh <dir>: copy the CI artifact (tonone-hook-<target> + SHA256SUMS)
# into tonone/bin and ../elephant/bin, verify checksums, and write each plugin's
# bin/STAMP from its own plugin.json version. Run at release time, commit the result.
# Usage: gh run download <id> -n rust-hooks-bin -D /tmp/dist && scripts/install-rust-bins.sh /tmp/dist
set -eu
src=${1:?usage: install-rust-bins.sh <artifact-dir>}
repo=$(cd "$(dirname "$0")/.." && pwd)
(cd "$src" && shasum -a 256 -c SHA256SUMS)

# A checksum proves the file matches CI, not that it is a runnable executable.
# Refuse anything without an ELF / 64-bit Mach-O header, then run the one that
# matches this machine. (Other platforms are covered by CI's build + test jobs.)
for f in "$src"/tonone-hook-*; do
	magic=$(od -An -tx1 -N4 "$f" | tr -d ' \n')
	case $magic in
	7f454c46 | cffaedfe) ;;
	*)
		echo "refusing $f: not an ELF/Mach-O executable (header $magic)" >&2
		exit 1
		;;
	esac
done
case $(uname -sm) in
"Darwin arm64") here=darwin-arm64 ;;
"Darwin x86_64") here=darwin-x64 ;;
"Linux x86_64") here=linux-x64 ;;
"Linux aarch64" | "Linux arm64") here=linux-arm64 ;;
*) here= ;;
esac
if [ -n "$here" ] && [ -f "$src/tonone-hook-$here" ]; then
	chmod +x "$src/tonone-hook-$here"
	echo '{}' | "$src/tonone-hook-$here" noop || {
		echo "self-test failed: tonone-hook-$here noop" >&2
		exit 1
	}
	echo "self-test ok: tonone-hook-$here"
fi
for plugin in "$repo" "$repo/../elephant"; do
	[ -f "$plugin/.claude-plugin/plugin.json" ] || {
		echo "skip $plugin (no plugin.json)"
		continue
	}
	version=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["version"])' "$plugin/.claude-plugin/plugin.json")
	mkdir -p "$plugin/bin"
	cp "$src"/tonone-hook-* "$plugin/bin/"
	printf '%s\n' "$version" >"$plugin/bin/STAMP"
	echo "installed 4 binaries + STAMP=$version into $plugin/bin"
done
