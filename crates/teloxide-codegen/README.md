# Bot API bindings for teloxide

The optional libraries cover all 426 types and 194 methods in the
[Bot API 10.5 snapshot](schema/api.json) from
[telers](https://github.com/Desiders/telers/blob/5e8a3e9485cd17b813ca3b14f1d23f65a1b9a66c/telers-codegen/schemas/api.json).
The libraries ship Rust source. Applications can build them without
`teloxide-codegen`, its JSON schema or a build script.

## Use a new method in an existing bot

Keep your usual prelude and import `addon` and the setters where needed.
The two dependencies must resolve to the same `teloxide-core` package to
share a `Bot`. For example, point both at the same checkout.

```toml
[dependencies]
teloxide = { path = "../teloxide/crates/teloxide" }
teloxide-methods = { path = "../teloxide/crates/teloxide-methods" }
```

```rust
use teloxide::prelude::*;
use teloxide_methods::{addon, setters::*, types::InputRichMessage};

async fn greet(bot: Bot, msg: Message) -> ResponseResult<()> {
    let chat = msg.chat.id;
    bot.send_message(chat, "Hello").await?;
    addon(&bot)
        .send_rich_message(chat, InputRichMessage::html("<b>Welcome</b>"))
        .disable_notification(true)
        .await?;
    Ok(())
}
```

`addon(&bot)` borrows the configured bot. Requests share its HTTP client,
token and API URL. Existing calls, dispatcher handlers and adaptors keep
using core's `Requester` and `Update`. Pass the underlying `Bot` to the
add-on. Settings on wrapper adaptors such as `DefaultParseMode` apply
only to calls through those adaptors.

In modules that only use the generated API, `teloxide_methods::prelude::*`
provides direct calls on `Bot` and the generated `requests::Requester` for
generic code. Importing both preludes makes common methods ambiguous.
For data only, depend on `teloxide-types`.

## Use generated types throughout a bot

For handlers, filters and requests to agree on the concrete `Message`,
`Update` and `Me` types, use the optional `teloxide-addon` package. It
compiles the existing teloxide dispatcher, dialogue, REPL and utilities
against `teloxide-methods`. A handler using the other package's
`Message` can compile but fail dependency injection at runtime.

The following dependency name also works with `#[derive(BotCommands)]`
in submodules. Keep your existing `use teloxide::prelude::*;`.

```toml
[dependencies]
teloxide = { package = "teloxide-addon", path = "../teloxide/crates/teloxide-addon", features = ["macros", "throttle", "cache-me"] }
```

For direct imports such as `teloxide_core::adaptors::DefaultParseMode`
use `teloxide::adaptors::DefaultParseMode`. Alternatively, give
`teloxide-methods` the dependency name `teloxide-core`.
The generated requester supports references, smart pointers, default
parse modes, tracing and type erasure. Default formatting is applied
when sending and preserves explicit modes and entities, including
those on individual items in an album.

The generated models include the fields and variants of the newer API.
Code that lists every field in a `Message` or `Me` literal, or matches
every variant of `AllowedUpdate`, may need updating. Prefer constructors
or JSON fixtures when testing handlers.

### Throttle sends and cache the bot profile

Enable `throttle` and `cache-me` on `teloxide-addon` as shown above, or
`throttle` and `cache_me` on `teloxide-methods`. Both packages expose
the adaptors through `RequesterExt` in their preludes.

```rust
use teloxide::{adaptors::throttle::Limits, prelude::*};

#[tokio::main]
async fn main() -> ResponseResult<()> {
    let bot = Bot::from_env().throttle(Limits::default()).cache_me();
    let me = bot.get_me().await?;
    let handler = Update::filter_guest_message().endpoint(|msg: Message| async move {
        log::info!("Guest message in {}", msg.chat.id);
        respond(())
    });
    log::info!("Listening as {}", me.username());
    Dispatcher::builder(bot, handler).build().dispatch().await;
    Ok(())
}
```

The cache holds the generated bot profile after a successful `get_me`.
Clones share it until `clear()` detaches the calling clone. Throttling
uses core's worker, per-chat limits and retry policy. Create it inside a
Tokio runtime. To control the worker yourself, use `Throttle::with_settings`
and spawn the returned future. The default retry policy uses `send_ref`
so core can replay requests. For a one-shot video stream, use
`Throttle::spawn_with_settings(bot, Settings::default().no_retry())`
and send the request by value. Import both types from
`teloxide::adaptors::throttle` in the add-on.

### Filter incoming events

`Update::filter_widget_query()` injects a `WidgetQuery`. The dispatcher
also includes the corresponding kind when it passes `allowed_updates`
to a listener. Chain message filters such as `Message::filter_live_photo()`
or `Message::filter_poll_option_added()` after `Update::filter_message()`.
Existing projections retain their teloxide names, including
`Update::filter_message_reaction_updated()`.

## Use an add-on result with an existing handler

The Rust field is `thread_id` on both sides. Convert the ID when passing
it to a request from the other crate. Telegram still receives the
`message_thread_id` key and a numeric RGB value.

```rust
use teloxide::prelude::*;
use teloxide_methods::{addon, setters::*, types::Rgb};

async fn open_topic(bot: Bot, chat: ChatId) -> ResponseResult<()> {
    let topic = addon(&bot)
        .create_forum_topic(chat, "Rust")
        .icon_color(Rgb::from_u32(0x6fb9f0))
        .await?;
    bot.send_message(chat, topic.name)
        .message_thread_id(topic.thread_id.into())
        .await?;
    Ok(())
}
```

## Compatibility

- All Telegram objects, identifiers, payloads and setters belong to the
  add-on, even where today's fields match core exactly. This lets a future
  schema change either side independently. IDs can be converted at the
  boundary. Build compound values such as keyboards with
  `teloxide_methods::types`. Use the add-on dispatcher for new events
  or poll directly with `addon(&bot).get_updates()`. Choose one polling
  loop per bot token.
- The requests use core's `Bot`, `JsonRequest`, `MultipartRequest` and error
  handling. The local `InputFile` wraps core's file source. Core owns the
  reader, file opening, multipart encoding and HTTP transfer. No core patch
  or second HTTP client is required.
- The 222 request signatures retain teloxide's separate targets. There are
  also two historical aliases, `kick_chat_member` and `get_chat_members_count`.
  `edit_message_text` returns a `Message`, while
  `edit_message_text_inline` returns `True`. Both call `editMessageText`.
- Familiar Rust representations include `ForumTopic.thread_id: ThreadId`,
  `ForumTopic.icon_color: Rgb`, `MessageKind`, `MediaKind` and the nested
  chat kinds. Older poll and gift replies populate the current wire fields.
  The legacy fields `correct_option_id` and `last_resale_star_count` are
  read views populated on decoding and by builders. Use the current
  fields for serialization. Direct assignments bypass these views.
  A quiz with several correct answers has no single answer. A resale
  in TON has no price in Stars.
- Telegram can omit file sizes and passport selfies. File sizes are
  `Option<u64>`, selfies are `Option<PassportFile>`, and `TopicId` can
  hold a 52-bit value. An ephemeral reply without a regular target has a
  default `MessageId(0)`, omitted from the wire.
- Use the existing setters `correct_option_id`, `exclude_limited` and
  `disable_web_page_preview` on their respective requests. They update
  the new Telegram fields. Direct reads of the removed payload fields
  need to use the current names. The chat targets of `send_game`,
  `send_checklist` and `edit_message_checklist` also accept usernames,
  so generic wrappers need an `Into<Recipient>` bound.
- `addon(&bot)` accepts existing IDs and file sources as arguments.
  Generated `Requester` calls and payload constructors take local file
  IDs directly, preserving expressions like `bot.get_file("abc".into())`.
  Request builders keep the wire spelling `.message_thread_id(...)`.
  Read `thread_id` on returned objects, including new events such as
  `MessageGenerationStopped`.

For large repeatable uploads prefer `InputFile::file(path)`. For a live
source, move the only `InputFile::read(reader)` into a request and await it
by value. Core can buffer the complete reader if another clone exists or
the request uses `send_ref()`. Set the client's timeout to cover the
entire transfer. The default is 17 seconds.

## Update the bindings

Only maintainers run the generator. From the workspace root, compare the
candidate with the checked-in snapshot and generated Rust.

```sh
candidate=../telers/telers-codegen/schemas/api.json
cargo run --locked -p teloxide-codegen --example check_schema -- "$candidate"
```

Review the reported fields, subtypes, argument order, constructors, enum
variants, derived traits and request results. A changed or removed Rust declaration makes
the comparison exit with a failure so it can be reviewed before replacing
the snapshot. Also review the [Bot API changelog](https://core.telegram.org/bots/api-changelog)
for constraints that a field table cannot express.

After updating the snapshot, regenerate the three libraries with one command.

```sh
cp "$candidate" crates/teloxide-codegen/schema/api.json
cargo run --locked -p teloxide-codegen
```

Review `src/generated.rs` in `teloxide-types`, `teloxide-methods` and
`teloxide-addon`. Commit them together with the schema. Update
the source link above. The following checks leave the bindings untouched.

```sh
cargo run --locked -p teloxide-codegen -- --check
cargo test --locked -p teloxide-codegen -p teloxide-types -p teloxide-methods --all-targets
cargo test --locked -p teloxide-methods --features throttle,cache_me --test bot_adaptors --test multipart
cargo test --locked -p teloxide-addon --features full --test examples --test dispatch --test filters
cargo clippy --locked -p teloxide-codegen -p teloxide-types -p teloxide-methods --all-targets --no-deps -- -D warnings
```

The generator normalizes the JSON once for all three libraries. Ordinary new
records, fields and requests need no per-name registration. For changes
requiring Rust-specific decisions, start here.

| Change | Relevant code |
| --- | --- |
| Identifier, scalar, URL or timestamp | [Field normalization](src/parser/fields.rs), [IDs](../teloxide-types/src/ids.rs), [scalars](../teloxide-types/src/scalar.rs) |
| Alternate method targets or results | [Method normalization](src/parser/methods.rs) |
| Tagged union or mutually exclusive fields | [Union normalization](src/parser/unions.rs) |
| Cache and throttle forwarding | [Core adaptors](src/core_adaptors.rs) |
| Dispatcher filters and listener subscriptions | [Dispatcher generation](src/dispatching.rs) |
| Requester adaptors and default formatting | [Forwarding](src/adaptors.rs) and [input traversal](src/parse_mode.rs) |
| Chat kinds and identity fields | [Chat generation](src/types/identity.rs) |
| Message service event, media group or fallback | [Message classification](src/parser/message.rs) |
| Entity tags and button variants | [Special types](src/types/special.rs) |
| Constructor, setter or getter | [Type generation](src/types.rs) and [helpers](../teloxide-types/src) |

The generator reads the original Rust modules in this checkout to keep
the cache, rate limiter, filter macros and dispatcher in sync. Regenerate
after updating these sources. A new `Update` payload automatically gets
a filter and an entry in the dispatcher's full set. Message filters use
the same media and service-event classification as the generated getters.
Optional objects explicitly described as service messages are recognized
automatically. Ambiguous new message fields need a layout in `split_message`.

Requests with a required chat recipient that send, forward or copy a
message and return messages or message IDs join the throttle queue.
Other calls, including chat actions and drafts, pass through. Review the
policy if Telegram introduces a different target or result shape.

The schema parser follows references through records, arrays and unions.
It determines which requests need multipart encoding and which records
and payloads support `PartialEq`, `Eq` and `Hash`.
The [upload generator](src/uploads.rs) emits private functions for
attachments reachable from requests. Empty direct multipart
object parts use the JSON text `{}` because the core serializer would
otherwise encode an empty struct as `{{}}`. This is visible as a string
when inspecting such a multipart payload with `serde_json::to_value`.

[Coverage tests](tests/coverage.rs) verify the generated API against the
schema and the original request methods. [Compatibility tests](tests/compatibility.rs)
compare fields, return types, names, receivers and argument counts.
The [example suite](../teloxide-addon/tests/examples.rs) imports the original
teloxide and teloxide-core examples as modules. It checks their bodies
without starting the bots. [Dispatch tests](../teloxide-addon/tests/dispatch.rs)
run commands and callback queries through the generated types. The request
tests exercise JSON and multipart requests against local servers. No bot
token is required.
