//! The forms in which images travel: the address under which the Web UI serves one, and the JSON
//! that `POST /api/tasks` takes for `prompt_images`.

use aiia_types::PromptImage;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::text::quote;

/// `image_url(task_id, index)`: `/api/tasks/<task_id>/images/<n>`. The task id is escaped, so a
/// slash or a space in it stays inside its segment.
pub fn image_url(task_id: &str, index: usize) -> String {
    format!("/api/tasks/{}/images/{index}", quote(task_id))
}

/// `encode_prompt_images(images)`: each image as `{"mime_type": ..., "data": <base64>}`.
pub fn encode_prompt_images(images: &[PromptImage]) -> Vec<Value> {
    images
        .iter()
        .map(|image| {
            json!({
                "mime_type": image.mime_type,
                "data": STANDARD.encode(&image.data),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_escapes_the_task_id_and_a_payload_is_standard_base64() {
        assert_eq!(image_url("t 1/x", 3), "/api/tasks/t%201%2Fx/images/3");
        let images = [PromptImage {
            mime_type: "image/png".to_owned(),
            data: vec![0xfb, 0xff, 0x00],
        }];
        let encoded = encode_prompt_images(&images);
        assert_eq!(
            serde_json::to_string(&encoded).expect("json"),
            r#"[{"mime_type":"image/png","data":"+/8A"}]"#
        );
    }

    /// The Web UI reads what this side sends with `parse_prompt_images`. The two must agree, or
    /// an image that was read would be dropped on the way.
    #[test]
    fn what_is_encoded_is_read_back_by_the_parser_of_the_routes() {
        let images = vec![
            PromptImage {
                mime_type: "image/png".to_owned(),
                data: b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec(),
            },
            PromptImage {
                mime_type: "image/jpeg".to_owned(),
                data: b"\xff\xd8\xff\xe0\0\x10JFIF".to_vec(),
            },
        ];

        let parsed = crate::web::uploads::prompt_images::parse_prompt_images(&Value::Array(
            encode_prompt_images(&images),
        ));

        assert_eq!(parsed, images.into_iter().map(Some).collect::<Vec<_>>());
    }
}
