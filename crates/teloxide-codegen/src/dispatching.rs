//! Generate dptree filters from the same variants and accessors as the types.
use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};

use crate::{
    ident,
    parser::message::{getter_name, split_message},
    NormalizedSchema, TypeKind,
};

pub(super) fn generate(schema: &NormalizedSchema) -> Result<TokenStream, String> {
    let update = schema.types.get("Update").ok_or("missing Update")?;
    let message = schema.types.get("Message").ok_or("missing Message")?;
    let parts = split_message(message, schema)?;
    let mut messages = Filters::default();
    let mut updates = Filters::default();
    let mut allowed = Vec::new();

    for (field, variant) in update.update_variants()? {
        let name = match field.name.as_str() {
            "message_reaction" => "message_reaction_updated",
            "message_reaction_count" => "message_reaction_count_updated",
            name => name,
        };
        updates.push(
            format_ident!("filter_{name}"),
            format!(" Filters out [`UpdateKind::{variant}`] objects."),
            quote! {
                dptree::filter_map_with_description(
                    DpHandlerDescription::of(AllowedUpdate::#variant),
                    |update: Update| match update.kind {
                        UpdateKind::#variant(value) => Some(value),
                        _ => None,
                    },
                )
            },
        );
        allowed.push(variant);
    }

    // These projections are metadata or aggregate getters, not media or
    // service-message variants.
    for (name, getter) in [
        ("from", "from"),
        ("migration", "chat_migration"),
        ("migration_from", "migrate_from_chat_id"),
        ("migration_to", "migrate_to_chat_id"),
        ("reply_to_message", "reply_to_message"),
        ("forward_origin", "forward_origin"),
        ("reply_to_story", "reply_to_story"),
    ] {
        messages.message(name, ident(getter)?, true);
    }
    for content in parts.media.into_iter().chain(parts.events) {
        let field = content.field;
        let getter = getter_name(&field.name)?;
        let name = match field.name.as_str() {
            "pinned_message" => "pinned".to_owned(),
            "supergroup_chat_created" => field.name.clone(),
            _ => getter.to_string(),
        };
        messages.message(&name, getter, !matches!(field.kind, TypeKind::Integer(_)));
    }
    let messages = messages.render("Message");
    let updates = updates.render("Update");

    Ok(quote! {
        use dptree::Handler;

        use crate::{
            dispatching::DpHandlerDescription,
            types::{AllowedUpdate, Message, Update, UpdateKind},
        };

        pub(crate) const ALLOWED_UPDATES: &[AllowedUpdate] = &[#(AllowedUpdate::#allowed,)*];

        mod private {
            use super::{Message, Update};

            pub trait Sealed {}
            impl Sealed for Message {}
            impl Sealed for Update {}
        }

        #updates
        #messages
    })
}

#[derive(Default)]
struct Filters {
    signatures: TokenStream,
    implementations: TokenStream,
}

impl Filters {
    fn message(&mut self, name: &str, getter: Ident, borrowed: bool) {
        let own = borrowed.then(|| quote!(.map(ToOwned::to_owned)));
        self.push(
            format_ident!("filter_{name}"),
            format!(" Applies the [`Message::{getter}`] filter."),
            quote! {
                dptree::filter_map(|message: Message| message.#getter() #own)
            },
        );
    }

    fn push(&mut self, name: Ident, doc: String, body: TokenStream) {
        let signature = quote!(fn #name() -> Handler<'static, Out, DpHandlerDescription>);
        self.signatures.extend(quote!(#[doc = #doc] #signature;));
        self.implementations.extend(quote!(#signature { #body }));
    }

    fn render(self, name: &str) -> TokenStream {
        let ty = format_ident!("{name}");
        let extension = format_ident!("{name}FilterExt");
        let doc = format!(" Filter methods for [`{ty}`].");
        let Self { signatures, implementations } = self;
        quote! {
            #[doc = #doc]
            pub trait #extension<Out>: private::Sealed {
                #signatures
            }

            impl<Out> #extension<Out> for #ty
            where
                Out: Send + Sync + 'static,
            {
                #implementations
            }
        }
    }
}
