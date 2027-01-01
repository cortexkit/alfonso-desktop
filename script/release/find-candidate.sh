#!/usr/bin/env bash
# Tags and publication rehearsals use an earlier release-branch run, not the
# jobs of their own run. Require the jobs that tested the files in that run.
set -euo pipefail
version=$1
run=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/release.yml/runs?head_sha=$GITHUB_SHA&event=push&status=success&per_page=100" \
  --jq "[.workflow_runs[] | select(.head_branch == \"release/$version\")] | first | .id // empty")
if [[ -z "$run" ]]; then
    echo "No green run on release/$version made files from $GITHUB_SHA. Push that branch first." >&2
    exit 1
fi
require_job() {
    local name=$1 found
    found=$(gh api --paginate "repos/$GITHUB_REPOSITORY/actions/runs/$run/jobs?per_page=100" \
      --jq ".jobs[] | select(.name == \"$name\" and .conclusion == \"success\") | .id")
    if [[ -z "$found" ]]; then
        echo "Release run $run has no successful job: $name." >&2
        exit 1
    fi
}
require_job 'Start the finished Intel Mac package'
require_job 'Check the finished packages together'
echo "run=$run" >> "$GITHUB_OUTPUT"
echo "The files are those of run $run." >> "$GITHUB_STEP_SUMMARY"
