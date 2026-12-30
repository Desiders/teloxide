//! Membership helpers that depend on Telegram's semantics.
use crate::{ChatMember, ChatMemberKind, ChatMemberUpdated, User};

use crate::UntilDate;

impl std::ops::Deref for ChatMember {
    type Target = ChatMemberKind;

    fn deref(&self) -> &Self::Target {
        &self.kind
    }
}

impl ChatMemberKind {
    #[must_use]
    pub fn is_privileged(&self) -> bool {
        self.status().is_privileged()
    }

    /// Restricted users can remain in the chat or be prevented from joining it.
    #[must_use]
    pub fn is_present(&self) -> bool {
        match self {
            Self::Left | Self::Banned(_) => false,
            Self::Restricted(member) => member.is_member,
            _ => true,
        }
    }

    #[must_use]
    pub fn custom_title(&self) -> Option<&str> {
        match self {
            Self::Owner(owner) => owner.custom_title.as_deref(),
            Self::Administrator(admin) => admin.custom_title.as_deref(),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_anonymous(&self) -> bool {
        match self {
            Self::Owner(owner) => owner.is_anonymous,
            Self::Administrator(admin) => admin.is_anonymous,
            _ => false,
        }
    }

    /// Expiration of the subscription, restriction or ban, if applicable.
    #[must_use]
    pub fn until_date(&self) -> Option<UntilDate> {
        match self {
            Self::Member(member) => member.until_date,
            Self::Restricted(member) => Some(member.until_date),
            Self::Banned(member) => Some(member.until_date),
            _ => None,
        }
    }
}

impl ChatMemberUpdated {
    /// The actor and the affected user, even when both refer to the same user.
    pub fn mentioned_users(&self) -> impl Iterator<Item = &User> {
        [&self.from, &self.new_chat_member.user].into_iter()
    }
}
