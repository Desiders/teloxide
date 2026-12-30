# Bot API codegen

From the workspace root, compare the [schema](schema/api.json) with the
[snapshot in telers](https://github.com/Desiders/telers/blob/5e8a3e9485cd17b813ca3b14f1d23f65a1b9a66c/telers-codegen/schemas/api.json).

```sh
schema=../telers/telers-codegen/schemas/api.json
cargo run --locked -p teloxide-codegen --example check_schema -- "$schema"
```

Review the diff, then regenerate and commit the bindings with the schema.

```sh
cp "$schema" crates/teloxide-codegen/schema/api.json
cargo run --locked -p teloxide-codegen
cargo run --locked -p teloxide-codegen -- --check
```
