//! Reading a form from a request: what `request.form` and `request.files` do on first use, as of
//! Flask 3.1 and Werkzeug 3.1.9.
//!
//! Only `multipart/form-data` and `application/x-www-form-urlencoded` are forms. The first is
//! read in pieces of 64 KiB while the body arrives. The second is read whole and decoded as
//! UTF-8. Any other body is handed back untouched for the route to read as JSON.
//!
//! The body is limited the way the development server of Werkzeug limits it. With a
//! `Content-Length`, the body is read up to that length, and a body that ends sooner is a client
//! that went away. Without one, the request is chunked and is read up to `MAX_CONTENT_LENGTH`. A
//! multipart form that reaches that limit is a `413`. A urlencoded form that reaches it is cut.

use axum::body::Body;
use axum::response::Response;
use futures_util::StreamExt;

use super::form::{Form, FormConfig, ParsedForm};
use super::multipart::{CHUNK_SIZE, DecodeError, MultipartParser};
use super::options::{parse_options_header, parse_qsl};
use crate::web::pages::ErrorPage;
use crate::web::{body, errors};

/// Why a form could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FormError {
    /// `RequestEntityTooLarge`: the request, a text field or the number of parts is over its
    /// limit. Answer `413` with `web::body::request_too_large_response`.
    #[error("the request is larger than the limits allow")]
    TooLarge,
    /// `ClientDisconnected`: the body ended before its `Content-Length`. Answer `400`.
    #[error("the client closed the connection before the body was complete")]
    Disconnected,
}

impl FormError {
    /// The answer that Flask gives for this error. A body that is too large is a `413` with the
    /// text of `web::body::request_too_large_response`. A client that went away is the `400`
    /// page of Werkzeug. `path`, `content_length` and `lang` are those of the request.
    pub fn into_response(self, path: &str, content_length: Option<u64>, lang: &str) -> Response {
        match self {
            Self::TooLarge => body::request_too_large_response(path, content_length, lang),
            Self::Disconnected => errors::error_page(ErrorPage::BadRequest, None),
        }
    }
}

/// What a request body is, once its content type is known.
#[derive(Debug)]
pub enum FormBody {
    /// The body was a form and has been read.
    Form(ParsedForm),
    /// The body is not a form. It has not been read.
    Other(Body),
}

enum Kind {
    Multipart(Box<MultipartParser>),
    UrlEncoded,
    /// A multipart form with no usable boundary. Werkzeug answers an empty form and reads
    /// nothing.
    Empty,
}

/// A form being read from the pieces of a body. The pieces may have any size.
pub struct FormStream {
    kind: Kind,
    /// `Content-Length`, or the largest body when there is none.
    limit: u64,
    /// The limit is the largest body and not a length that was announced.
    is_max: bool,
    /// Bytes taken from the body so far.
    taken: u64,
    /// Bytes taken and not yet given to the parser.
    pending: Vec<u8>,
    /// Bytes given to the parser.
    consumed: u64,
    /// The parse cannot succeed, so the rest of the body is of no use.
    finished: bool,
}

impl FormStream {
    /// Starts reading a form. `None` when the content type is not a form type, so the body is
    /// not to be read as one. Fails when `content_length` is over the limit, whatever the content
    /// type is: Werkzeug checks it when the request stream is first used.
    pub fn begin(
        content_type: Option<&str>,
        content_length: Option<u64>,
        config: &FormConfig,
    ) -> Result<Option<Self>, FormError> {
        if content_length.is_some_and(|length| length > config.max_content_length) {
            return Err(FormError::TooLarge);
        }
        // A request without a content type has no form to parse, whatever else it holds.
        let Some(content_type) = content_type.filter(|value| !value.is_empty()) else {
            return Ok(None);
        };
        let (media_type, options) = parse_options_header(Some(content_type));
        let kind = match media_type.to_lowercase().as_str() {
            "multipart/form-data" => match MultipartParser::new(
                options.get("boundary").unwrap_or(""),
                config.max_form_memory_size,
                config.max_form_parts,
                config.retention,
            ) {
                Ok(parser) => Kind::Multipart(Box::new(parser)),
                Err(_) => Kind::Empty,
            },
            "application/x-www-form-urlencoded" => Kind::UrlEncoded,
            _ => return Ok(None),
        };
        let finished = matches!(kind, Kind::Empty);
        Ok(Some(Self {
            kind,
            limit: content_length.unwrap_or(config.max_content_length),
            is_max: content_length.is_none(),
            taken: 0,
            pending: Vec::new(),
            consumed: 0,
            finished,
        }))
    }

    /// Whether the stream can use more of the body. It cannot once the parse has failed, and
    /// Werkzeug reads no further than the limit.
    pub fn wants_more(&self) -> bool {
        !self.finished && self.taken < self.limit
    }

    /// Gives the stream more of the body. What lies past the limit is dropped.
    pub fn push(&mut self, data: &[u8]) -> Result<(), FormError> {
        if self.finished {
            return Ok(());
        }
        let room = self.limit.saturating_sub(self.taken);
        let take = usize::try_from(room).map_or(data.len(), |room| room.min(data.len()));
        self.taken += take as u64;
        self.pending.extend_from_slice(&data[..take]);
        // A urlencoded body is decoded when it is complete.
        if matches!(self.kind, Kind::Multipart(_)) {
            self.feed_multipart()?;
        }
        Ok(())
    }

    /// Gives whole pieces of 64 KiB to the parser, as Werkzeug reads them. The last piece of a
    /// body that has a length is the rest of it.
    fn feed_multipart(&mut self) -> Result<(), FormError> {
        loop {
            let want = self.piece_size();
            if want == 0 || self.pending.len() < want {
                return Ok(());
            }
            let piece: Vec<u8> = self.pending.drain(..want).collect();
            self.give(Some(&piece))?;
            if self.finished {
                return Ok(());
            }
            self.consumed += want as u64;
            // Werkzeug reads again after a piece, and a read at the largest body is refused.
            if self.is_max && self.consumed >= self.limit {
                return Err(FormError::TooLarge);
            }
        }
    }

    /// The size of the next read: 64 KiB, or what is left up to the limit.
    fn piece_size(&self) -> usize {
        let left = self.limit.saturating_sub(self.consumed);
        usize::try_from(left).map_or(CHUNK_SIZE, |left| left.min(CHUNK_SIZE))
    }

    fn give(&mut self, piece: Option<&[u8]>) -> Result<(), FormError> {
        let Kind::Multipart(parser) = &mut self.kind else {
            return Ok(());
        };
        match parser.feed(piece) {
            Ok(()) => Ok(()),
            Err(DecodeError::TooLarge) => Err(FormError::TooLarge),
            // Werkzeug raises a `ValueError` and the request goes on with an empty form.
            Err(DecodeError::Invalid) => {
                self.finished = true;
                Ok(())
            }
        }
    }

    /// The form, once the body has ended.
    pub fn finish(mut self) -> Result<ParsedForm, FormError> {
        if matches!(self.kind, Kind::UrlEncoded) {
            return self.finish_urlencoded();
        }
        if self.finished {
            return Ok(ParsedForm::default());
        }
        // A piece that is shorter than asked for is the end of the body.
        if !self.pending.is_empty() {
            let piece = std::mem::take(&mut self.pending);
            self.give(Some(&piece))?;
            self.consumed += piece.len() as u64;
        }
        if self.finished {
            return Ok(ParsedForm::default());
        }
        if !self.is_max && self.consumed < self.limit {
            return Err(FormError::Disconnected);
        }
        self.give(None)?;
        let Kind::Multipart(parser) = self.kind else {
            return Ok(ParsedForm::default());
        };
        if self.finished {
            return Ok(ParsedForm::default());
        }
        let (form, files) = parser.finish();
        Ok(ParsedForm { form, files })
    }

    fn finish_urlencoded(self) -> Result<ParsedForm, FormError> {
        if !self.is_max && self.taken < self.limit {
            return Err(FormError::Disconnected);
        }
        // A body that is not UTF-8 is no form. Werkzeug's `ValueError` is not an error here.
        let Ok(text) = String::from_utf8(self.pending) else {
            return Ok(ParsedForm::default());
        };
        let form = Form::from_pairs(
            parse_qsl(&text)
                .into_iter()
                .map(|(name, value)| (Some(name), value)),
        );
        Ok(ParsedForm {
            form,
            ..ParsedForm::default()
        })
    }
}

/// Reads a form from a body that is complete: a test, or a request that was read already. `None`
/// when the content type is not a form type.
pub fn parse_form(
    content_type: Option<&str>,
    content_length: Option<u64>,
    body: &[u8],
    config: &FormConfig,
) -> Result<Option<ParsedForm>, FormError> {
    let Some(mut stream) = FormStream::begin(content_type, content_length, config)? else {
        return Ok(None);
    };
    stream.push(body)?;
    stream.finish().map(Some)
}

/// Reads a form from the body of a request as it arrives. A body that is not a form is handed
/// back unread.
pub async fn read_form(
    body: Body,
    content_type: Option<&str>,
    content_length: Option<u64>,
    config: &FormConfig,
) -> Result<FormBody, FormError> {
    let Some(mut stream) = FormStream::begin(content_type, content_length, config)? else {
        return Ok(FormBody::Other(body));
    };
    let mut data = body.into_data_stream();
    while stream.wants_more() {
        match data.next().await {
            Some(Ok(piece)) => stream.push(&piece)?,
            Some(Err(_)) => return Err(FormError::Disconnected),
            None => break,
        }
    }
    stream.finish().map(FormBody::Form)
}
