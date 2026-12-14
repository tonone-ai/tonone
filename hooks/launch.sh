#!/bin/sh
# launch.sh <hook> : run the Rust hook if an installed binary matches this
# plugin version, else the JS hook. stdin/stdout/exit code pass through.
# Falls back when the binary is missing, not executable, cannot be exec'd (126/127),
# or bin/STAMP differs from plugin.json "version". Never after the binary has
# started: a crash must not re-run side effects. Pure sh, no forks beyond uname (hot path).
case ${0} in
*/*) here=${0%/*} ;;
*) here=. ;;
esac
root=${here}/..
name=${1}
case ${name} in
warden_guard) js=team/warden/hooks/warden-guard.js ;;
apex_guard) js=team/apex/hooks/apex-guard.js ;;
form_design_lint) js=team/form/hooks/form-design-lint.js ;;
apex_decisions) js=team/apex/hooks/apex-decisions.js ;;
pr_attribution) js=hooks/tonone-pr-attribution.js ;;
session_tracker) js=hooks/tonone-session-tracker.js ;;
agent_tracker) js=hooks/tonone-agent-tracker.js ;;
statusline_setup) js=hooks/tonone-statusline-setup.js ;;
star_ask) js=hooks/tonone-star-ask.js ;;
onboard) js=hooks/tonone-onboard.js ;;
notify) js=hooks/tonone-notify.js ;;
*) exit 0 ;;
esac
case $(uname -sm) in
"Darwin arm64") t=darwin-arm64 ;;
"Darwin x86_64") t=darwin-x64 ;;
"Linux x86_64") t=linux-x64 ;;
"Linux aarch64" | "Linux arm64") t=linux-arm64 ;;
*) t= ;;
esac
bin=${root}/bin/tonone-hook-${t}
if [ -n "${t}" ] && [ -x "${bin}" ] && [ -r "${root}/bin/STAMP" ] && [ -r "${root}/.claude-plugin/plugin.json" ]; then
	read -r stamp <"${root}/bin/STAMP"
	want=
	while IFS= read -r line; do
		case ${line} in
		*'"version"'*)
			want=${line#*'"version"'}
			want=${want#*'"'}
			want=${want%%'"'*}
			break
			;;
		*) ;;
		esac
	done <"${root}/.claude-plugin/plugin.json"
	if [ -n "${stamp}" ] && [ "${stamp}" = "${want}" ]; then
		"${bin}" "${name}"
		rc=$?
		# 126/127: the binary could not be executed (wrong CPU, corrupt file), so it
		# never ran and nothing happened yet: safe to fall back. Any other code,
		# including a crash, is final.
		[ "${rc}" -eq 126 ] || [ "${rc}" -eq 127 ] || exit "${rc}"
	fi
fi
exec node "${root}/${js}"
