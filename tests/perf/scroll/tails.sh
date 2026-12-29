#!/usr/bin/env bash
# The supplied wrapper creates the sandbox, sets up services, and runs the example.
set -eu
if (( $# < 3 )); then
    echo "usage: $0 destination core sandbox-wrapper [arg ...] < cases" >&2
    exit 2
fi
dir=$1 core=$2
shift 2
mkdir "$dir"
while IFS="|" read -r name action pre call options || [[ -n "$name" ]]; do
    [[ -z "$name" || "$name" == "#"* ]] && continue
    [[ "$name" =~ ^[[:alnum:]_-]+$ && ! -e "$dir/$name.log" ]] || { echo "bad or repeated case name: $name" >&2; exit 2; }
    read -ra settings <<< "$options"
    "$@" "$core" "$name" "DUX_TAIL_ACTION=$action" "DUX_TAIL_PRE=$pre" "DUX_TAIL_CALL=$call" \
        "${settings[@]}" </dev/null > "$dir/$name.log"
done
gawk -f "$(dirname "$0")/tails.awk" "$dir"/*.log
