#!/usr/bin/env bash
# bench-hooks.sh - cold-start benchmark for every node hook declared in
#   tonone/hooks/hooks.json, tonone/team/*/hooks/hooks.json, elephant/hooks/hooks.json
# Each hook runs RUNS times (default 20) with a minimal fixture event on stdin,
# CLAUDE_PLUGIN_ROOT set, HOME and cwd = a fresh temp dir (no real state touched),
# network proxied to a dead port. tonone-update-check.js is skipped (network).
# Prints median ms per hook and the serial sum for the Bash Pre+PostToolUse path.
# Usage: scripts/bench-hooks.sh [runs]
set -u

RUNS="${1:-20}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TONONE="$(cd "$HERE/.." && pwd)"
ELEPHANT="$(cd "$TONONE/../elephant" 2>/dev/null && pwd || true)"
SKIP_RE='tonone-update-check\.js$'

for bin in jq node python3; do
	command -v "$bin" >/dev/null 2>&1 || {
		echo "bench-hooks: missing $bin" >&2
		exit 1
	}
done

WORK="$(mktemp -d)" || exit 1
[ -d "$WORK" ] || exit 1
trap 'rm -rf "$WORK"' EXIT

# Emit "event, matcher, command" separated by US (0x1f; tab would collapse empty fields) for every hook in a hooks.json.
# Handles the object form (hooks -> event -> [{matcher, hooks:[{command}]}])
# and the flat list form used by team/*/hooks/hooks.json.
list_hooks() {
	jq -r '
    .hooks
    | if type == "object" then
        to_entries[] | .key as $e | .value[] | (.matcher // "") as $m
        | .hooks[] | [$e, $m, (.command // "")] | join("\u001f")
      else
        .[] | [(.event // ""), (.tool // ""), (.command // "")] | join("\u001f")
      end' "$1" 2>/dev/null
}

# tool_name for a matcher: first alternative, else Bash
tool_for() {
	local m="${1%%|*}"
	case "$m" in "" | "*") echo Bash ;; *) echo "$m" ;; esac
}

make_fixture() { # event matcher cwd -> JSON on stdout
	local event="$1" tool cwd="$3"
	tool="$(tool_for "$2")"
	jq -n -c --arg ev "$event" --arg tool "$tool" --arg cwd "$cwd" '
    {hook_event_name: $ev, session_id: "bench-session", cwd: $cwd,
     transcript_path: ($cwd + "/transcript.jsonl"), source: "startup",
     message: "bench"}
    + (if ($ev == "PreToolUse" or $ev == "PostToolUse") then
        {tool_name: $tool,
         tool_input: (if $tool == "Bash" then {command: "ls -la"}
                      elif $tool == "Agent" then {subagent_type: "tonone:relay", prompt: "bench"}
                      elif $tool == "Skill" then {skill: "tonone:relay"}
                      else {file_path: ($cwd + "/bench.txt"), content: "hello", old_string: "a", new_string: "b"} end),
         tool_response: {}}
      else {} end)'
}

# time_runs root script fixture home -> "median_ms nonzero_exits"
time_runs() {
	python3 -I - "$1" "$2" "$3" "$4" "$RUNS" <<'PY'
import os, statistics, subprocess, sys, time
root, script, fixture, home, runs = sys.argv[1:6]
data = open(fixture, "rb").read()
env = {
    "PATH": os.environ.get("PATH", ""),
    "HOME": home,
    "CLAUDE_PLUGIN_ROOT": root,
    "CLAUDECODE": "1",
    "CLAUDE_CODE_ENTRYPOINT": "cli",
    "HTTP_PROXY": "http://127.0.0.1:9", "HTTPS_PROXY": "http://127.0.0.1:9",
    "ALL_PROXY": "http://127.0.0.1:9",
}
times, bad = [], 0
for _ in range(int(runs)):
    t = time.perf_counter()
    try:
        p = subprocess.run(["node", os.path.join(root, script)], input=data, env=env,
                           cwd=home, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           timeout=10)
        bad += p.returncode != 0
    except subprocess.TimeoutExpired:
        bad += 1
    times.append((time.perf_counter() - t) * 1000)
print("%.0f %d" % (statistics.median(times), bad))
PY
}

ROWS="$WORK/rows"
: >"$ROWS"
SEEN="$WORK/seen"
: >"$SEEN"

bench_file() { # hooks.json root
	local json="$1" root="$2" event matcher cmd script key home fix res ms bad bashpath
	[ -f "$json" ] || return 0
	while IFS=$'\037' read -r event matcher cmd; do
		# only `node "${CLAUDE_PLUGIN_ROOT}/<path>.js"` commands
		script="$(printf '%s' "$cmd" | sed -n 's#^node "\${CLAUDE_PLUGIN_ROOT}/\(.*\.js\)".*#\1#p')"
		[ -n "$script" ] || continue
		key="$root|$event|$matcher|$script"
		grep -qxF "$key" "$SEEN" && continue
		printf '%s\n' "$key" >>"$SEEN"
		if printf '%s' "$script" | grep -Eq "$SKIP_RE"; then
			printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$event" "${matcher:--}" "$(basename "$script")" "skip" "-" 0 >>"$ROWS"
			continue
		fi
		home="$(mktemp -d "$WORK/home.XXXXXX")"
		fix="$home.json"
		make_fixture "$event" "$matcher" "$home" >"$fix"
		res="$(time_runs "$root" "$script" "$fix" "$home")"
		ms="${res% *}"
		bad="${res#* }"
		bashpath=0
		case "$event" in
		PreToolUse | PostToolUse)
			if [ -z "$matcher" ] || printf 'Bash' | grep -Eq "^(${matcher})\$"; then bashpath=1; fi
			;;
		esac
		printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$event" "${matcher:--}" "$(basename "$script")" "$ms" "$bad" "$bashpath" >>"$ROWS"
	done < <(list_hooks "$json")
}

bench_file "$TONONE/hooks/hooks.json" "$TONONE"
for f in "$TONONE"/team/*/hooks/hooks.json; do bench_file "$f" "$TONONE"; done
[ -n "$ELEPHANT" ] && bench_file "$ELEPHANT/hooks/hooks.json" "$ELEPHANT"

echo "cold node hooks, median of $RUNS runs (ms)"
awk -F'\t' '
  BEGIN { printf "%-13s %-26s %-30s %6s %4s\n", "EVENT", "MATCHER", "HOOK", "MS", "ERR" }
  { printf "%-13s %-26s %-30s %6s %4s%s\n", $1, substr($2,1,26), $3, $4, $5, ($6 ? "  *" : "")
    if ($6 && $4 != "skip") { total += $4; n++ } }
  END { printf "\nBash path (Pre+PostToolUse, serial, * rows): %d hooks, %d ms\n", n, total }
' "$ROWS"
