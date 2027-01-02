# Remote setup

The dashboard can dispatch a workflow only when Settings allow it and a token is stored. Play then asks for confirmation before it calls `gh`. A second click while that start is running is ignored. Without a token, the Commands dialog stays the start. Copy-paste needs no token. Commands never dispatch.

## Create a token

1. On GitHub, open Settings, Developer settings, Fine-grained personal access tokens.
2. Limit the token to the repositories you dispatch: `5imonk/sdo` for evaluation, and the Pareo repository for a study.
3. Grant repository permissions: Actions read and write, Contents read. Contents read is for status and for checking that the scenario is on the branch. Do not grant admin rights.
4. Set an expiry. Copy the token once.

## Store it

1. Open Settings, Remote in the dashboard.
2. Paste the token. Enable dispatch only if this machine should start workflows.
3. Save. The server writes `.dashboard.json` with mode `0600`. The file is gitignored.
4. The settings response says whether a token is set. It never returns the token.

The token does not go into logs, scenarios, command lines, reports, or presets. A child `gh` process receives `GH_TOKEN` only for that call.

## Check

`main` only registers `eval.yml`. The eval code, the workflow, and `ci/scenarios/` live on `eval/standalone`. Dispatch with `--ref eval/standalone`. Library, index, and datasets still come from `sdo_ref`, `mtree_ref`, and `data_ref`.

Dispatch a draft only after the scenario file is committed and pushed to the chosen branch. The dashboard compares the local blob with that branch. A missing scenario on the remote, or a local commit that is not pushed, is an error, not a silent local start.

CI then prepares data once: it checks out `sdo-data`, maps each `external/` path through `providers/manifest.toml` of that checkout, fetches only the providers those paths need, and fails before any shard if an ARFF file is missing.

## Rotate or revoke

Revoke the token on GitHub, then clear it in Settings or paste the new one. Clearing the field removes it from `.dashboard.json`.

## Second person

The second person creates their own token with the same repository limits. They do not copy `.dashboard.json` from another machine. They set data and report paths for their checkout, paste their token, and leave dispatch off until the scenario branch is the one they can push.

A shared machine uses one local token file per user account. The file is not committed and not placed under `out/`.
