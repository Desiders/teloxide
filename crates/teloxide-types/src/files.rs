use std::{borrow::Cow, path::PathBuf};

use teloxide_core::types::InputFile as CoreInputFile;

use crate::{FileId, FileUniqueId};

/// A Telegram upload or remote file reference. The underlying core file owns
/// the source and its attachment ID throughout serialization and sending.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(transparent)]
pub struct InputFile(CoreInputFile);

impl InputFile {
    /// Ask Telegram to fetch the URL.
    #[must_use]
    pub fn url(url: url::Url) -> Self {
        Self(CoreInputFile::url(url))
    }

    /// Reuse a file already uploaded to Telegram.
    pub fn file_id(file_id: FileId) -> Self {
        Self(CoreInputFile::file_id(file_id.into()))
    }

    /// Open a local file on each send.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self(CoreInputFile::file(path))
    }

    /// Upload bytes kept in memory.
    pub fn memory(data: impl Into<bytes::Bytes>) -> Self {
        Self(CoreInputFile::memory(data))
    }

    /// Upload a reader. Core can buffer the complete input for shared readers
    /// (clones or `send_ref`). Prefer [`Self::file`] for large, repeatable
    /// uploads.
    pub fn read(reader: impl tokio::io::AsyncRead + Send + Unpin + 'static) -> Self {
        Self(CoreInputFile::read(reader))
    }

    /// Set the file name used by Telegram.
    #[must_use]
    pub fn file_name(self, name: impl Into<Cow<'static, str>>) -> Self {
        Self(self.0.file_name(name))
    }
}

impl From<CoreInputFile> for InputFile {
    fn from(file: CoreInputFile) -> Self {
        Self(file)
    }
}

impl From<InputFile> for CoreInputFile {
    fn from(file: InputFile) -> Self {
        file.0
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
