//! The HTML that the request layer answers with: the error pages of Werkzeug, the 404 page and
//! the sign-in page.
//!
//! The two templates are copies of `templates/not_found.html` and `templates/sign_in.html` of
//! the Python tree. They are rendered with `minijinja`. Jinja2 escapes `&`, `<`, `>`, `'` and `"`
//! to `&amp;`, `&lt;`, `&gt;`, `&#39;` and `&#34;`, and minijinja escapes more characters, so
//! automatic escaping is off here and [`html_escape`] does it by hand.

use std::sync::OnceLock;

use minijinja::{AutoEscape, Environment, context};

const SIGN_IN_TEMPLATE: &str = include_str!("templates/sign_in.html");
const NOT_FOUND_TEMPLATE: &str = include_str!("templates/not_found.html");

fn environment() -> &'static Environment<'static> {
    static ENVIRONMENT: OnceLock<Environment<'static>> = OnceLock::new();
    ENVIRONMENT.get_or_init(|| {
        let mut env = Environment::new();
        env.set_auto_escape_callback(|_| AutoEscape::None);
        env.add_template("sign_in.html", SIGN_IN_TEMPLATE)
            .expect("sign_in.html is a valid template");
        env.add_template("not_found.html", NOT_FOUND_TEMPLATE)
            .expect("not_found.html is a valid template");
        env
    })
}

/// `markupsafe.escape`.
pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The HTML error pages of Werkzeug, whose text the Web UI keeps for the errors that it does
/// not turn into JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorPage {
    BadRequest,
    Forbidden,
    NotFound,
    MethodNotAllowed,
    PayloadTooLarge,
    InternalServerError,
}

impl ErrorPage {
    pub fn status(self) -> u16 {
        match self {
            Self::BadRequest => 400,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::PayloadTooLarge => 413,
            Self::InternalServerError => 500,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::BadRequest => "Bad Request",
            Self::Forbidden => "Forbidden",
            Self::NotFound => "Not Found",
            Self::MethodNotAllowed => "Method Not Allowed",
            Self::PayloadTooLarge => "Request Entity Too Large",
            Self::InternalServerError => "Internal Server Error",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::BadRequest => {
                "The browser (or proxy) sent a request that this server could not understand."
            }
            Self::Forbidden => {
                "You don't have the permission to access the requested resource. It is either \
                 read-protected or not readable by the server."
            }
            Self::NotFound => {
                "The requested URL was not found on the server. If you entered the URL manually \
                 please check your spelling and try again."
            }
            Self::MethodNotAllowed => "The method is not allowed for the requested URL.",
            Self::PayloadTooLarge => "The data value transmitted exceeds the capacity limit.",
            Self::InternalServerError => {
                "The server encountered an internal error and was unable to complete your \
                 request. Either the server is overloaded or there is an error in the application."
            }
        }
    }

    /// The page, with the standard description or `description` in its place.
    pub fn body(self, description: Option<&str>) -> String {
        let name = html_escape(self.name());
        let text = html_escape(description.unwrap_or_else(|| self.description()));
        format!(
            "<!doctype html>\n<html lang=en>\n<title>{} {name}</title>\n<h1>{name}</h1>\n<p>{}</p>\n",
            self.status(),
            text.replace('\n', "<br>"),
        )
    }
}

/// The 404 page of the Web UI, with the path that was asked for.
pub fn render_not_found(request_path: &str, csp_nonce: &str) -> String {
    environment()
        .get_template("not_found.html")
        .and_then(|template| {
            template.render(context! {
                request_path => html_escape(request_path),
                csp_nonce => csp_nonce,
            })
        })
        .unwrap_or_else(|_| fallback_not_found(request_path))
}

/// What Python answers when the template is missing. It also covers a failed render.
fn fallback_not_found(request_path: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"UTF-8\">\
         <title>Page not found</title></head><body>\
         <h1>404: page or question not found</h1>\
         <p>Path: <code>{}</code></p>\
         <p><a href=\"/\">Return to home</a></p></body></html>",
        html_escape(request_path)
    )
}

/// What the sign-in page needs to know.
#[derive(Debug, Clone, Copy)]
pub struct SignInPage<'a> {
    /// Does the server have a token at all?
    pub token_configured: bool,
    /// Does the server listen on every address, so that this computer can make the token?
    pub can_make_token_here: bool,
    pub port: u16,
    /// Seconds that the client must wait, or 0.
    pub wait_seconds: u64,
    pub csp_nonce: &'a str,
}

/// The sign-in page. A template that cannot be rendered is a bug in the copy of the template, so
/// the failure shows as an error page body, not as a panic in a request.
pub fn render_sign_in(page: &SignInPage<'_>) -> String {
    environment()
        .get_template("sign_in.html")
        .and_then(|template| {
            template.render(context! {
                token_configured => page.token_configured,
                can_make_token_here => page.can_make_token_here,
                port => page.port,
                wait_seconds => page.wait_seconds,
                csp_nonce => page.csp_nonce,
            })
        })
        .unwrap_or_else(|_| ErrorPage::InternalServerError.body(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werkzeug_pages_have_the_exact_text() {
        assert_eq!(
            ErrorPage::NotFound.body(None),
            "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n\
             <p>The requested URL was not found on the server. If you entered the URL manually \
             please check your spelling and try again.</p>\n"
        );
        assert!(
            ErrorPage::Forbidden
                .body(None)
                .contains("You don&#39;t have the permission")
        );
        assert!(
            ErrorPage::BadRequest
                .body(Some("Host 'a\"b<c' is not trusted."))
                .contains("<p>Host &#39;a&#34;b&lt;c&#39; is not trusted.</p>")
        );
    }

    #[test]
    fn the_not_found_page_shows_the_escaped_path() {
        let page = render_not_found("/a<b>&'\"/c", "NONCE");
        assert!(page.contains("/a&lt;b&gt;&amp;&#39;&#34;/c"));
        assert!(page.contains("<script nonce=\"NONCE\">"));
    }

    #[test]
    fn the_sign_in_page_follows_the_token_state() {
        let page = render_sign_in(&SignInPage {
            token_configured: true,
            can_make_token_here: false,
            port: 8081,
            wait_seconds: 7,
            csp_nonce: "N",
        });
        assert!(page.contains("data-token-configured=\"yes\""));
        assert!(page.contains("data-wait-seconds=\"7\""));
        assert!(page.contains("id=\"sign-in-form\""));
        let none = render_sign_in(&SignInPage {
            token_configured: false,
            can_make_token_here: true,
            port: 8081,
            wait_seconds: 0,
            csp_nonce: "N",
        });
        assert!(none.contains("http://127.0.0.1:8081/api/system/rotate-api-token"));
        assert!(!none.contains("id=\"sign-in-form\""));
    }
}
