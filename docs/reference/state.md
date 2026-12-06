# State on disk

What inkemu keeps on disk for each app between runs.

`<state root>/<app_id>/` holds `state.json` (`ctx.state`), `files/` (`ctx.storage`), `appfiles/` (`ctx.files`),
`lock.json` and `shots/`. On the device `ctx.storage` and `ctx.files` are two directories too (`XTApps/<app_id>/files/`
and `/AppFiles/<app_id>/`); inkemu keeps the device's quota (128 MiB, 512 files) on `files/` and the 512-file limit on
`appfiles/`. The state root is
`.emu/` in the working directory, or `$INKEMU_STATE_ROOT`. `--fresh` wipes the app state first, both file directories
included, then seeds `files/` from `<fixtures dir>/files/`. A file added, edited or removed in `files/` or
`appfiles/` while an `Emu` runs is what the app sees from its next call on, and the app's own saves leave it alone.

`Emu(state_dir=...)` and `--state DIR` replace `<state root>/<app_id>` for one run; `secrets.json` stays under the state root.
