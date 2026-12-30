# macOS app bundles

From the runtime checkout, build Calendar with its Go backend and QML tree.

```sh
cargo xtask bundle --app ../dux-calendar --release
```

The output is an ad hoc signed app in `target/bundle`. Use `--out <folder>`
to change the destination. For a separate app identifier and profile, pass
`--trial <folder>`. The build requires Go and the macOS command line tools.

## Bundle layout

`dux-mac-app` starts the app's daemon and loads the runtime library. It
forwards Dock events, file opens, links and appearance changes through
`dqr_set_app_handler`.

The bundler reads `macos/app.json` from the app checkout when available.
Otherwise it uses the [built-in app descriptions](../xtask/apps).
See [the manifest parser](../crates/dux-mac-app/src/app.rs) for supported fields.

## Data

Calendar keeps its settings and local data in
`~/Library/Application Support/dev.duxlabs.calendar`. Logs and compiled QML
live under `~/Library/Logs` and `~/Library/Caches` with the same identifier.
For a one-off profile, run

```sh
open "target/bundle/Dux Calendar.app" --args --profile "$(mktemp -d)"
```
