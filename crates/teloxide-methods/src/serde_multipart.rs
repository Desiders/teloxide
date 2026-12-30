#[path = "../../teloxide-core/src/serde_multipart/error.rs"]
mod error;
#[path = "../../teloxide-core/src/serde_multipart/serializers.rs"]
#[allow(clippy::multiple_bound_locations)]
mod serializers;

use std::future::Future;

use reqwest::multipart::Form;
use serde::Serialize;

use crate::{requests::MultipartPayload, types::InputFile};
use error::Error;
use serializers::MultipartSerializer;

// The form already contains the serialized attachment ID. Take ownership
// of the stream without cloning the payload or buffering the file.
pub(crate) fn take_file(file: &mut InputFile) -> InputFile {
    std::mem::replace(file, InputFile::file_id(Default::default()))
}

pub(crate) fn to_form<T: Serialize + MultipartPayload>(
    value: &mut T,
) -> Result<impl Future<Output = Form>, Error> {
    let form = value.serialize(MultipartSerializer::new())?;
    let mut files = Vec::new();
    value.move_files(&mut |file| files.push(file));
    Ok(attach(form, files))
}

pub(crate) fn to_form_ref<T: Serialize + MultipartPayload>(
    value: &T,
) -> Result<impl Future<Output = Form>, Error> {
    let form = value.serialize(MultipartSerializer::new())?;
    let mut files = Vec::new();
    value.copy_files(&mut |file| files.push(file));
    Ok(attach(form, files))
}

async fn attach(mut form: Form, files: Vec<InputFile>) -> Form {
    for file in files {
        form = file.attach(form).await;
    }
    form
}
