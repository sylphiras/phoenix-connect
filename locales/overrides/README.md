# Text overrides

Put JSON files here with the same layout as `locales/<lang>/` to change any text
on your own server without editing the main translation files, for example
`overrides/en/common.json` with `{ "app": { "tagline": "Our gaming crew's home" } }`.

Overrides are merged on top of the language at build time (`phoenix update` rebuilds).
