//! The limits on one upload request. Port of the constants of `web_ui_routes/_upload_helpers.py`.
//!
//! The defence has four layers. The first is the size of the whole request
//! (`web::body::MAX_CONTENT_LENGTH`), which the form reader enforces while it reads. The second
//! is the cap on one file. The third is the cap on the number of images and on their total size.
//! The fourth is the validator, which checks that a file is an image.

/// `IMAGE_FIELD_PREFIX`: an image sits in a form field whose name starts with this, in lower
/// case. Files in other fields are never read.
pub const IMAGE_FIELD_PREFIX: &str = "image_";

/// `MAX_IMAGES_PER_REQUEST`: the images taken from one request.
pub const MAX_IMAGES_PER_REQUEST: usize = 10;

/// `MAX_TOTAL_UPLOAD_BYTES`: the bytes of all images taken from one request.
pub const MAX_TOTAL_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// `MAX_FILE_SIZE_BYTES`: the bytes of one image. A file is read up to one byte more, which is
/// enough to see that it is over.
pub const MAX_FILE_SIZE_BYTES: u64 = 10 * 1024 * 1024;

/// `is_image_field`: whether a form field name is one that holds an image.
pub fn is_image_field(name: &str) -> bool {
    name.starts_with(IMAGE_FIELD_PREFIX)
}

/// The three limits that the image reader applies. Python reads them from module constants. A
/// value lets a test use small limits, so that a case does not need megabytes of data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadCaps {
    /// The most images taken from one request.
    pub max_images: usize,
    /// The most bytes of all the images taken from one request.
    pub max_total_bytes: u64,
    /// The most bytes of one image.
    pub max_file_bytes: u64,
}

impl UploadCaps {
    /// The limits of the Web UI.
    pub const WEB_UI: Self = Self {
        max_images: MAX_IMAGES_PER_REQUEST,
        max_total_bytes: MAX_TOTAL_UPLOAD_BYTES,
        max_file_bytes: MAX_FILE_SIZE_BYTES,
    };
}
