//! Shrinking a picture in the browser: the part of `compressImage` that needs a decoder and a
//! canvas.
//!
//! `Compressor` decides everything: the size, the quality, the formats and when to stop. This file
//! decodes the picture, draws it, asks the canvas for a blob, and reports each answer. The picture
//! comes out as a `File` of the same name rules and the same `lastModified` as the old script
//! makes.

use aiia_ui_core::image_rules::{
    Begin, Blob, Compressor, EncodeRequest, FileMeta, Outcome, Step, canvas_has_alpha, compresses,
};
use aiia_ui_web::dom;
use js_sys::{Array, Object, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    CanvasRenderingContext2d, File, FilePropertyBag, HtmlCanvasElement, HtmlImageElement,
    ImageBitmap,
};

use super::ImagePage;

/// No decoder of the browser reads the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the picture cannot be decoded")]
pub(super) struct Undecodable;

/// A decoded picture and what frees it.
enum Decoded<'a> {
    Bitmap(ImageBitmap),
    Image {
        image: HtmlImageElement,
        url: String,
        page: &'a ImagePage,
    },
}

impl Decoded<'_> {
    fn size(&self) -> (u32, u32) {
        match self {
            Decoded::Bitmap(bitmap) => (bitmap.width(), bitmap.height()),
            // `img.naturalWidth || img.width || 0`.
            Decoded::Image { image, .. } => (
                Some(image.natural_width())
                    .filter(|width| *width > 0)
                    .unwrap_or_else(|| image.width()),
                Some(image.natural_height())
                    .filter(|height| *height > 0)
                    .unwrap_or_else(|| image.height()),
            ),
        }
    }

    fn draw(&self, context: &CanvasRenderingContext2d, width: u32, height: u32) {
        let (width, height) = (f64::from(width), f64::from(height));
        let drawn = match self {
            Decoded::Bitmap(bitmap) => {
                context.draw_image_with_image_bitmap_and_dw_and_dh(bitmap, 0.0, 0.0, width, height)
            }
            Decoded::Image { image, .. } => context
                .draw_image_with_html_image_element_and_dw_and_dh(image, 0.0, 0.0, width, height),
        };
        if let Err(error) = drawn {
            super::warn("drawImage", &error);
        }
    }
}

impl Drop for Decoded<'_> {
    fn drop(&mut self) {
        match self {
            Decoded::Bitmap(bitmap) => bitmap.close(),
            Decoded::Image { url, page, .. } => page.revoke_object_url(url),
        }
    }
}

/// `requestAnimationFrame(callback)` as a future.
async fn next_frame() {
    let Ok(window) = dom::window() else {
        return;
    };
    let promise = Promise::new(&mut |resolve, _reject| {
        if let Err(error) = window.request_animation_frame(&resolve) {
            // The old script falls back on a timer of 16 ms. A window that refuses a frame has no
            // timer to give either, so the call goes on at once.
            super::warn("requestAnimationFrame", &error);
            report_call(resolve.call0(&JsValue::NULL));
        }
    });
    report_call(JsFuture::from(promise).await);
}

/// `canvas.toBlob(callback, type, quality)` as a future. A canvas that gives no blob, or that
/// throws, gives `None`.
async fn to_blob(canvas: &HtmlCanvasElement, mime: &str, quality: f64) -> Option<web_sys::Blob> {
    let promise = Promise::new(&mut |resolve, _reject| {
        let asked = canvas.to_blob_with_type_and_encoder_options(
            &resolve,
            mime,
            &JsValue::from_f64(quality),
        );
        if let Err(error) = asked {
            super::warn("toBlob", &error);
            report_call(resolve.call1(&JsValue::NULL, &JsValue::NULL));
        }
    });
    JsFuture::from(promise)
        .await
        .ok()
        .and_then(|value| value.dyn_into::<web_sys::Blob>().ok())
}

fn context_of(canvas: &HtmlCanvasElement, alpha: bool) -> Option<CanvasRenderingContext2d> {
    let options = Object::new();
    Reflect::set(&options, &"alpha".into(), &alpha.into()).ok()?;
    Reflect::set(&options, &"willReadFrequently".into(), &false.into()).ok()?;
    canvas
        .get_context_with_context_options("2d", &options)
        .ok()??
        .dyn_into()
        .ok()
}

/// Set `imageSmoothingEnabled` and `imageSmoothingQuality = "high"`. A canvas forgets them when it
/// is resized, so they are set after each resize.
fn smooth(context: &CanvasRenderingContext2d) {
    context.set_image_smoothing_enabled(true);
    report_call(Reflect::set(
        context,
        &"imageSmoothingQuality".into(),
        &"high".into(),
    ));
}

/// A call whose answer the page does not use. A failure is logged, and the page goes on.
fn report_call<T>(result: Result<T, JsValue>) {
    if let Err(error) = result {
        super::warn("canvas call", &error);
    }
}

fn has_function(target: &JsValue, name: &str) -> bool {
    Reflect::get(target, &name.into()).is_ok_and(|value| value.is_function())
}

/// A `File` of a blob, with the name and type that the shrink chose and the time of the original.
fn file_of(blob: &web_sys::Blob, name: &str, mime: &str, last_modified: f64) -> Option<File> {
    let options = FilePropertyBag::new();
    options.set_type(mime);
    options.set_last_modified(last_modified);
    File::new_with_blob_sequence_and_options(&Array::of1(blob), name, &options).ok()
}

impl ImagePage {
    /// `decodeImageSource(file)`: `createImageBitmap` when the browser has it, else an `Image`
    /// loaded from an object URL.
    async fn decode<'a>(&'a self, file: &File) -> Result<Decoded<'a>, Undecodable> {
        if let Ok(window) = dom::window()
            && has_function(window.as_ref(), "createImageBitmap")
            && let Ok(promise) = window.create_image_bitmap_with_blob(file)
            && let Ok(bitmap) = JsFuture::from(promise).await
            && let Ok(bitmap) = bitmap.dyn_into::<ImageBitmap>()
        {
            return Ok(Decoded::Bitmap(bitmap));
        }
        self.load_via_object_url(file).await
    }

    /// `_loadImageViaObjectURL(file)`.
    async fn load_via_object_url<'a>(&'a self, file: &File) -> Result<Decoded<'a>, Undecodable> {
        let image = HtmlImageElement::new().map_err(|_| Undecodable)?;
        let url = self.create_object_url(file).ok_or(Undecodable)?;
        let element = image.clone();
        let source = url.clone();
        let promise = Promise::new(&mut |resolve, reject| {
            element.set_onload(Some(&resolve));
            element.set_onerror(Some(&reject));
            element.set_src(&source);
        });
        if JsFuture::from(promise).await.is_err() {
            self.revoke_object_url(&url);
            return Err(Undecodable);
        }
        Ok(Decoded::Image {
            image,
            url,
            page: self,
        })
    }

    /// `compressImage(file)`: the file that goes out, which is the picked one when shrinking does
    /// not help.
    pub(super) async fn compress(&self, file: &File) -> Result<File, Undecodable> {
        let meta = FileMeta::new(&file.name(), &file.type_(), file.size());
        if !compresses(&meta.mime) {
            return Ok(file.clone());
        }
        let Ok(canvas) = dom::create("canvas").and_then(|element| {
            element
                .dyn_into::<HtmlCanvasElement>()
                .map_err(|_| aiia_ui_web::WebError::Js("not a canvas".to_owned()))
        }) else {
            return Ok(file.clone());
        };
        let Some(context) = context_of(&canvas, canvas_has_alpha(&meta.mime)) else {
            return Ok(file.clone());
        };
        let decoded = self.decode(file).await?;
        let (width, height) = decoded.size();
        let mut compressor = match Compressor::begin(&meta, Some((width, height))) {
            Begin::Keep => return Ok(file.clone()),
            Begin::Undecodable => return Err(Undecodable),
            Begin::Encode(compressor) => compressor,
        };

        let mut request = compressor.first_request();
        loop {
            let blob = ask(&canvas, &context, &decoded, &request).await;
            let mime = blob.as_ref().map(web_sys::Blob::type_).unwrap_or_default();
            let answer = blob.as_ref().map(|blob| Blob {
                size: blob.size(),
                mime: &mime,
            });
            match compressor.on_blob(answer) {
                Step::Done(Outcome::Original) => return Ok(file.clone()),
                Step::Done(Outcome::Compressed { name, mime }) => {
                    let made = blob
                        .as_ref()
                        .and_then(|blob| file_of(blob, &name, &mime, file.last_modified()));
                    return Ok(made.unwrap_or_else(|| file.clone()));
                }
                Step::Encode(next) => request = next,
            }
        }
    }
}

/// One request of the compressor: resize and draw when it says so, then ask for the blob.
async fn ask(
    canvas: &HtmlCanvasElement,
    context: &CanvasRenderingContext2d,
    decoded: &Decoded<'_>,
    request: &EncodeRequest,
) -> Option<web_sys::Blob> {
    if request.draw {
        canvas.set_width(request.width);
        canvas.set_height(request.height);
        smooth(context);
        next_frame().await;
        decoded.draw(context, request.width, request.height);
    }
    to_blob(canvas, request.mime, request.quality).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_undecodable_picture_has_a_message() {
        assert_eq!(Undecodable.to_string(), "the picture cannot be decoded");
    }
}
