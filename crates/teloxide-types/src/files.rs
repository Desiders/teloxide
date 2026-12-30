use crate::{FileId, FileUniqueId};

// Compile the streaming implementation with this crate's FileId and
// InputSticker.
#[path = "../../teloxide-core/src/types/input_file.rs"]
#[allow(dead_code, rustdoc::broken_intra_doc_links)]
mod input_file;
pub use input_file::InputFile;

impl InputFile {
    #[doc(hidden)]
    pub async fn attach(self, form: reqwest::multipart::Form) -> reqwest::multipart::Form {
        if self.needs_attach() {
            let id = self.id().to_owned();
            if let Some(part) = self.into_part() {
                return form.part(id, part.await);
            }
        }
        form
    }
}

/// Telegram file metadata. File sizes can have up to 52 significant bits.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FileMeta {
    #[serde(rename = "file_id")]
    pub id: FileId,
    #[serde(rename = "file_unique_id")]
    pub unique_id: FileUniqueId,
    #[serde(rename = "file_size", skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

impl std::ops::Deref for crate::PassportFile {
    type Target = FileMeta;

    fn deref(&self) -> &Self::Target {
        &self.file
    }
}
