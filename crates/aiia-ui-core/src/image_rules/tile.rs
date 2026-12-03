//! The tile of one picture in the strip: what `DOMSecurity.createImagePreview` of `dom-security.js`
//! builds.
//!
//! The tile is a small tree of [`Node`] values. The page crate turns the tree into elements and
//! hooks the clicks. The tree holds the shape, the class names and the texts, so a host test can
//! compare them with what the old code builds. A click says what it does ([`Click`]), and the page
//! asks [`open_arguments`] when the click happens, because the old handler reads the item then and
//! not when the tile was built.

use super::list::Item;

/// The words that a tile and the large view take from the page: its translator and its number
/// format. Both belong to the language on screen.
pub trait Words {
    /// `AIIA_I18N.t(key, params)`. The arguments of the picture code are all texts.
    fn t(&self, key: &str, params: &[(&str, &str)]) -> String;

    /// `AIIA_I18N.formatNumber(value, { maximumFractionDigits })`.
    fn number(&self, value: f64, max_fraction_digits: u32) -> String;
}

/// What a click on a node does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// The thumbnail opens the large view with [`open_arguments`].
    Open,
    /// The remove button takes the picture out of the list.
    Remove,
}

/// An element of the tile.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub tag: &'static str,
    pub id: Option<String>,
    pub class: Option<&'static str>,
    pub text: Option<String>,
    pub src: Option<String>,
    pub alt: Option<String>,
    pub attrs: Vec<(&'static str, String)>,
    pub click: Option<Click>,
    pub children: Vec<Node>,
}

impl Node {
    fn new(tag: &'static str, class: Option<&'static str>) -> Self {
        Node {
            tag,
            class,
            ..Node::default()
        }
    }

    fn with_text(mut self, text: String) -> Self {
        self.text = Some(text);
        self
    }

    fn with_children(mut self, children: Vec<Node>) -> Self {
        self.children = children;
        self
    }
}

/// What the large view gets when the thumbnail is clicked: `openImageModal(src, name, size)`.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenArguments {
    pub src: String,
    pub name: String,
    pub size: f64,
}

/// `previewUrl || base64 || ""`, `name || ""` and `size || 0`. A size that is zero or not a number
/// is 0.
pub fn open_arguments<F>(item: &Item<F>) -> OpenArguments {
    let pick = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    OpenArguments {
        src: pick(&item.preview_url)
            .or_else(|| pick(&item.base64))
            .unwrap_or_default(),
        name: item.name.clone(),
        size: if item.size == 0.0 || item.size.is_nan() {
            0.0
        } else {
            item.size
        },
    }
}

/// `DOMSecurity.createImagePreview(item, isLoading)`.
///
/// A picture that is still being shrunk shows a spinner and the word for processing. A picture
/// that is ready shows the thumbnail, the remove button and its name and size in kilobytes with
/// one digit. A picture without a preview URL has the text `undefined` for the source, as the old
/// code assigns it.
pub fn tile<F>(item: &Item<F>, loading: bool, words: &dyn Words) -> Node {
    let mut root = Node::new("div", Some("image-preview-item"));
    root.id = Some(tile_id(&item.id));
    if loading {
        let spinner = Node::new("div", Some("loading-spinner"));
        let label = Node::new("div", None).with_text(words.t("status.processing", &[]));
        let busy = Node::new("div", Some("image-loading")).with_children(vec![spinner, label]);
        root.children = vec![busy];
        return root;
    }

    let mut thumbnail = Node::new("img", Some("image-preview-thumbnail"));
    thumbnail.src = Some(
        item.preview_url
            .clone()
            .unwrap_or_else(|| "undefined".to_owned()),
    );
    thumbnail.alt = Some(item.name.clone());
    thumbnail.click = Some(Click::Open);

    let mut remove = Node::new("button", Some("image-preview-remove")).with_text("×".to_owned());
    remove
        .attrs
        .push(("aria-label", words.t("page.removeImage", &[])));
    remove.click = Some(Click::Remove);

    let size = words.number(item.size / 1024.0, 1);
    let info = Node::new("div", Some("image-preview-info")).with_text(words.t(
        "status.sizeLabelKB",
        &[("name", &item.name), ("size", &size)],
    ));

    root.children = vec![thumbnail, remove, info];
    root
}

/// The id of the element of a tile, which `renderImagePreview` and `removeImage` look up.
pub fn tile_id(id: &str) -> String {
    format!("preview-{id}")
}
