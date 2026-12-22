#!/bin/sh
# Stage the rendered gate-statistics and commit-cost Markdown views.
# Also measures the committing session's cost and stages it;
# a measurement failure is recorded as null fields, never blocks the commit.
# Stages the run-data directory last so the commit carries its own run records.
# The report, run-data and run-data index locations are those .vg-project.toml declares; an undeclared one is not
# staged. With an index location only that is staged (the run data lies outside the repository).

set -u
location() {
    python3 -c '
import sys, tomllib
with open(".vg-project.toml", "rb") as stream:
    print(tomllib.load(stream).get(sys.argv[1], {}).get(sys.argv[2], ""))
' "$1" "$2" 2>/dev/null
}
artifacts=$(location artifacts location)
reports=$(location reports location)
[ -z "$reports" ] && [ -n "$artifacts" ] && reports="$artifacts/vg-reports"
run_data=$(location run_data location)
[ -z "$run_data" ] && [ -n "$artifacts" ] && run_data="$artifacts/vg-run-data"
run_data_index=$(location run_data index_location)
[ -n "$run_data_index" ] && run_data="$run_data_index"
if command -v vg >/dev/null 2>&1; then
    vg measure agent_stats --run-data-record full >/dev/null 2>&1 || true
else
    uv run vg measure agent_stats --run-data-record full >/dev/null 2>&1 || true
fi
if [ -n "$reports" ]; then
    git add "$reports/gates/gate-stats.md" 2>/dev/null || true
    git add "$reports/measurements/commit-cost.md" 2>/dev/null || true
fi
if [ -n "$run_data" ]; then
    git add "$run_data/" 2>/dev/null || true
fi
exit 0
