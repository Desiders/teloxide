//! Compile the original bots as modules so their entry points never run.

extern crate teloxide_addon as teloxide;
// The original examples import both crates by their published names.
extern crate teloxide_methods as teloxide_core;

macro_rules! examples {
    ($($module:ident => $path:literal,)*) => {
        $(
            #[path = $path]
            #[allow(dead_code)]
            mod $module;
        )*

        #[test]
        fn covers_all_examples() {
            use std::{collections::BTreeSet, fs, path::Path};

            let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            let mut covered = BTreeSet::from([$($path),*]);
            for name in ["teloxide", "teloxide-core"] {
                for file in fs::read_dir(crates.join(name).join("examples")).unwrap() {
                    let path = file.unwrap().path();
                    if path.extension().is_some_and(|ext| ext == "rs") {
                        let file = path.file_name().unwrap().to_str().unwrap();
                        let source = format!("../../{name}/examples/{file}");
                        assert!(covered.remove(source.as_str()), "missing {source}");
                    }
                }
            }
            assert!(covered.is_empty(), "unexpected examples {covered:?}");
        }
    };
}

examples! {
    admin => "../../teloxide/examples/admin.rs",
    buttons => "../../teloxide/examples/buttons.rs",
    chat_member_updates => "../../teloxide/examples/chat_member_updates.rs",
    command => "../../teloxide/examples/command.rs",
    db_remember => "../../teloxide/examples/db_remember.rs",
    deep_linking => "../../teloxide/examples/deep_linking.rs",
    dialogue => "../../teloxide/examples/dialogue.rs",
    dispatching_features => "../../teloxide/examples/dispatching_features.rs",
    heroku_ping_pong => "../../teloxide/examples/heroku_ping_pong.rs",
    inline => "../../teloxide/examples/inline.rs",
    middlewares => "../../teloxide/examples/middlewares.rs",
    middlewares_fallible => "../../teloxide/examples/middlewares_fallible.rs",
    ngrok_ping_pong => "../../teloxide/examples/ngrok_ping_pong.rs",
    purchase => "../../teloxide/examples/purchase.rs",
    shared_state => "../../teloxide/examples/shared_state.rs",
    throw_dice => "../../teloxide/examples/throw_dice.rs",
    erased => "../../teloxide-core/examples/erased.rs",
    self_info => "../../teloxide-core/examples/self_info.rs",
}
