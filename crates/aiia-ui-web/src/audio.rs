//! Web Audio, the `<audio>` element and a chosen sound file, behind traits.
//!
//! The notification manager plays a sound through an `AudioContext` when it can and through an
//! `<audio>` element when it cannot. [`AudioHost`] makes the context and the element, and
//! fetches a sound. [`AudioContext`] is one context. [`SoundFile`] is a file that the person chose
//! in the settings dialog. [`WebAudioHost`] is the real one, and [`doubles`] holds stand-ins that
//! run on the host and write what happens to a [`crate::notify::doubles::Trace`].
//!
//! A browser keeps a context locked until the person has used the page, and `resume()` then waits
//! for a gesture. The call that resumes a context happens when [`AudioContext::resume`] is called,
//! so the caller can make it inside the gesture handler.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

use js_sys::{Array, Function, Reflect, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{FileReader, HtmlAudioElement};

use crate::dom;
use crate::error::WebError;
use crate::events::Listener;
use crate::notify::LocalFuture;

/// A decoded sound.
pub trait Buffer {
    /// The length in seconds.
    fn duration(&self) -> f64;
    /// The concrete buffer, for the context that made it.
    fn as_any(&self) -> &dyn Any;
}

/// One `AudioContext`.
pub trait AudioContext {
    /// `context.state`, as the browser writes it. Safari adds `interrupted` to the three words of
    /// the standard, so the state is text and not an enum.
    fn state(&self) -> String;
    /// `context.sampleRate`.
    fn sample_rate(&self) -> f64;
    /// `context.resume()`. The call happens now. A locked context answers only after the person
    /// has used the page, so the future may stay pending for as long as that takes.
    fn resume(&self) -> LocalFuture<Result<(), WebError>>;
    /// `context.decodeAudioData(bytes)`. The call happens now.
    fn decode(&self, bytes: &[u8]) -> LocalFuture<Result<Rc<dyn Buffer>, WebError>>;
    /// A buffer of one channel that holds these samples.
    fn create_buffer(&self, samples: &[f32], sample_rate: f64) -> Result<Rc<dyn Buffer>, WebError>;
    /// Play a buffer once, through a gain node that is set to `volume`. The volume must be a
    /// number in the range 0 to 1, or the browser refuses it.
    fn play(&self, buffer: &dyn Buffer, volume: f64) -> Result<(), WebError>;
    /// Call `handler` each time the state changes. Dropping the guard stops it.
    fn on_state_change(&self, handler: Rc<dyn Fn()>) -> Result<Box<dyn Any>, WebError>;
}

/// The audio that the page can reach.
pub trait AudioHost {
    /// `new (window.AudioContext || window.webkitAudioContext)()`. `Ok(None)` when the browser has
    /// neither.
    fn create_context(&self) -> Result<Option<Rc<dyn AudioContext>>, WebError>;
    /// `fetch(url)` and the bytes of the answer. The old page does not look at the status, so a
    /// page that is not found comes back as bytes that do not decode.
    fn fetch_bytes(&self, url: &str) -> LocalFuture<Result<Vec<u8>, WebError>>;
    /// `new Audio(url)`, its volume, and `play()`. The call to `play()` happens now. The future
    /// ends when the browser settles the promise of `play()`.
    fn play_element(
        &self,
        url: &str,
        volume: f64,
    ) -> Result<LocalFuture<Result<(), WebError>>, WebError>;
}

/// A file that the person chose.
pub trait SoundFile {
    fn name(&self) -> String;
    /// `file.type`.
    fn mime(&self) -> String;
    /// `file.size`.
    fn size(&self) -> f64;
    /// `FileReader.readAsDataURL(file)`.
    fn read_data_uri(&self) -> LocalFuture<Result<String, WebError>>;
}

fn js_error(value: &JsValue) -> WebError {
    WebError::from_js(value)
}

struct WebBuffer(web_sys::AudioBuffer);

impl Buffer for WebBuffer {
    fn duration(&self) -> f64 {
        self.0.duration()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// An `AudioContext` of the browser.
pub struct WebAudioContext {
    context: web_sys::AudioContext,
}

/// A value that the browser takes as a float. A call with a value that is not finite throws in
/// JavaScript, and `web-sys` has no way to carry that out of a setter.
fn finite(value: f64) -> Result<f64, WebError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(WebError::Js(
            "The provided float value is non-finite.".to_owned(),
        ))
    }
}

impl AudioContext for WebAudioContext {
    fn state(&self) -> String {
        Reflect::get(&self.context, &JsValue::from_str("state"))
            .ok()
            .and_then(|state| state.as_string())
            .unwrap_or_default()
    }

    fn sample_rate(&self) -> f64 {
        f64::from(self.context.sample_rate())
    }

    fn resume(&self) -> LocalFuture<Result<(), WebError>> {
        match self.context.resume() {
            Ok(promise) => Box::pin(async move {
                JsFuture::from(promise)
                    .await
                    .map(|_| ())
                    .map_err(|error| js_error(&error))
            }),
            Err(error) => Box::pin(std::future::ready(Err(js_error(&error)))),
        }
    }

    fn decode(&self, bytes: &[u8]) -> LocalFuture<Result<Rc<dyn Buffer>, WebError>> {
        let promise = self
            .context
            .decode_audio_data(&Uint8Array::from(bytes).buffer())
            .map_err(|error| js_error(&error));
        Box::pin(async move {
            let decoded = JsFuture::from(promise?)
                .await
                .map_err(|error| js_error(&error))?;
            let buffer = decoded
                .dyn_into::<web_sys::AudioBuffer>()
                .map_err(|_| WebError::Js("the decoder gave no audio buffer".to_owned()))?;
            Ok(Rc::new(WebBuffer(buffer)) as Rc<dyn Buffer>)
        })
    }

    fn create_buffer(&self, samples: &[f32], sample_rate: f64) -> Result<Rc<dyn Buffer>, WebError> {
        let length = u32::try_from(samples.len())
            .map_err(|_| WebError::Js("the buffer is too long".to_owned()))?;
        // The rate is a float of 32 bits in the browser, and the context's own rate is one.
        let buffer = self
            .context
            .create_buffer(1, length, sample_rate as f32)
            .map_err(|error| js_error(&error))?;
        buffer
            .copy_to_channel(samples, 0)
            .map_err(|error| js_error(&error))?;
        Ok(Rc::new(WebBuffer(buffer)))
    }

    fn play(&self, buffer: &dyn Buffer, volume: f64) -> Result<(), WebError> {
        let buffer = buffer
            .as_any()
            .downcast_ref::<WebBuffer>()
            .ok_or_else(|| WebError::Js("the buffer was not made by this context".to_owned()))?;
        let source = self
            .context
            .create_buffer_source()
            .map_err(|error| js_error(&error))?;
        let gain = self
            .context
            .create_gain()
            .map_err(|error| js_error(&error))?;
        source.set_buffer(Some(&buffer.0));
        source
            .connect_with_audio_node(&gain)
            .map_err(|error| js_error(&error))?;
        gain.connect_with_audio_node(&self.context.destination())
            .map_err(|error| js_error(&error))?;
        // The browser keeps the value as a float of 32 bits.
        gain.gain().set_value(finite(volume)? as f32);
        source
            .start_with_when(0.0)
            .map_err(|error| js_error(&error))
    }

    fn on_state_change(&self, handler: Rc<dyn Fn()>) -> Result<Box<dyn Any>, WebError> {
        let listener = Listener::add(
            self.context.as_ref(),
            "statechange",
            move |_: web_sys::Event| {
                handler();
            },
        )?;
        Ok(Box::new(listener))
    }
}

/// The audio of the browser.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebAudioHost;

impl AudioHost for WebAudioHost {
    fn create_context(&self) -> Result<Option<Rc<dyn AudioContext>>, WebError> {
        let window = dom::window()?;
        // `window.AudioContext || window.webkitAudioContext`: the first one that is not falsy.
        let constructor = ["AudioContext", "webkitAudioContext"]
            .into_iter()
            .filter_map(|name| Reflect::get(&window, &JsValue::from_str(name)).ok())
            .find(|value| !value.is_falsy());
        let Some(constructor) = constructor else {
            return Ok(None);
        };
        let constructor = constructor
            .dyn_into::<Function>()
            .map_err(|_| WebError::Js("AudioContext is not a constructor".to_owned()))?;
        let context = Reflect::construct(&constructor, &Array::new())
            .map_err(|error| js_error(&error))?
            .unchecked_into::<web_sys::AudioContext>();
        Ok(Some(Rc::new(WebAudioContext { context })))
    }

    fn fetch_bytes(&self, url: &str) -> LocalFuture<Result<Vec<u8>, WebError>> {
        let window = dom::window();
        let url = url.to_owned();
        Box::pin(async move {
            let response = JsFuture::from(window?.fetch_with_str(&url))
                .await
                .map_err(|error| js_error(&error))?
                .dyn_into::<web_sys::Response>()
                .map_err(|_| WebError::Js("fetch gave no response".to_owned()))?;
            let buffer = JsFuture::from(response.array_buffer().map_err(|error| js_error(&error))?)
                .await
                .map_err(|error| js_error(&error))?;
            Ok(Uint8Array::new(&buffer).to_vec())
        })
    }

    fn play_element(
        &self,
        url: &str,
        volume: f64,
    ) -> Result<LocalFuture<Result<(), WebError>>, WebError> {
        let audio = HtmlAudioElement::new_with_src(url).map_err(|error| js_error(&error))?;
        audio.set_volume(finite(volume)?);
        let promise = audio.play().map_err(|error| js_error(&error))?;
        Ok(Box::pin(async move {
            // The element stays alive until the sound ends, since the browser holds a playing one.
            let _audio = audio;
            JsFuture::from(promise)
                .await
                .map(|_| ())
                .map_err(|error| js_error(&error))
        }))
    }
}

/// A `File` from an `<input type="file">`.
pub struct WebSoundFile {
    file: web_sys::File,
}

impl WebSoundFile {
    pub fn new(file: web_sys::File) -> Self {
        Self { file }
    }
}

/// What a read has so far, and who waits for it.
#[derive(Default)]
struct ReadState {
    result: Option<Result<String, WebError>>,
    waker: Option<Waker>,
}

impl ReadState {
    fn finish(state: &RefCell<Self>, result: Result<String, WebError>) {
        let mut state = state.borrow_mut();
        state.result.get_or_insert(result);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }
}

/// A `FileReader` that is reading. Dropping it stops the read and takes the handlers off, so a
/// late event never reaches a closure that is gone.
struct Reading {
    reader: FileReader,
    _on_load: Closure<dyn FnMut()>,
    _on_error: Closure<dyn FnMut()>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.reader.set_onload(None);
        self.reader.set_onerror(None);
        if self.reader.ready_state() == FileReader::LOADING {
            self.reader.abort();
        }
    }
}

impl SoundFile for WebSoundFile {
    fn name(&self) -> String {
        self.file.name()
    }

    fn mime(&self) -> String {
        self.file.type_()
    }

    fn size(&self) -> f64 {
        self.file.size()
    }

    fn read_data_uri(&self) -> LocalFuture<Result<String, WebError>> {
        let file = self.file.clone();
        Box::pin(async move {
            let reader = FileReader::new().map_err(|error| js_error(&error))?;
            let state = Rc::new(RefCell::new(ReadState::default()));

            let loaded = Rc::clone(&state);
            let source = reader.clone();
            let on_load = Closure::<dyn FnMut()>::new(move || {
                let text = source
                    .result()
                    .ok()
                    .and_then(|result| result.as_string())
                    .unwrap_or_default();
                ReadState::finish(&loaded, Ok(text));
            });
            let failed = Rc::clone(&state);
            let on_error = Closure::<dyn FnMut()>::new(move || {
                ReadState::finish(&failed, Err(WebError::Js("FileReader error".to_owned())));
            });
            reader.set_onload(Some(on_load.as_ref().unchecked_ref()));
            reader.set_onerror(Some(on_error.as_ref().unchecked_ref()));
            let _reading = Reading {
                reader: reader.clone(),
                _on_load: on_load,
                _on_error: on_error,
            };
            reader
                .read_as_data_url(&file)
                .map_err(|error| js_error(&error))?;

            std::future::poll_fn(|context| {
                let mut state = state.borrow_mut();
                match state.result.take() {
                    Some(result) => Poll::Ready(result),
                    None => {
                        state.waker = Some(context.waker().clone());
                        Poll::Pending
                    }
                }
            })
            .await
        })
    }
}

pub mod doubles {
    //! Stand-ins for the audio of the browser, for tests on the host.
    //!
    //! They write `audio` and `fetch` events to the trace of [`crate::notify::doubles`]. A test
    //! scripts the answers through the public fields.

    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    use serde_json::{Value, json};

    use super::*;
    use crate::notify::doubles::{Trace, resolved};

    /// A number as `JSON.stringify` writes it: a whole number has no fraction.
    fn number(value: f64) -> Value {
        if value.is_finite() && value.fract() == 0.0 && value.abs() < 9.0e15 {
            json!(value as i64)
        } else {
            json!(value)
        }
    }

    /// A decoded or created buffer. The label says which one it is: `buffer#1` is the first that
    /// the world made.
    #[derive(Debug)]
    pub struct FakeBuffer {
        pub label: String,
        pub duration: f64,
    }

    impl Buffer for FakeBuffer {
        fn duration(&self) -> f64 {
            self.duration
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// What one call of `decodeAudioData` gives.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Decoded {
        /// A buffer of this length in seconds.
        Seconds(f64),
        /// The call rejects with this message.
        Fails(String),
    }

    /// What `resume()` does.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Resume {
        /// The context runs.
        Runs,
        /// The promise settles and the context still does not run.
        Stays,
        /// The promise rejects with this message.
        Throws(String),
        /// The promise never settles: a context that waits for a gesture.
        Hangs,
    }

    /// A `statechange` handler, and whether its guard is still held.
    type StateHandler = (Rc<Cell<bool>>, Rc<dyn Fn()>);

    pub struct FakeAudioContext {
        trace: Trace,
        counter: Rc<Cell<u32>>,
        pub state: RefCell<String>,
        pub sample_rate: Cell<f64>,
        pub resume: RefCell<Resume>,
        /// The answers of `decode`, one for each call. The last one repeats.
        pub decode: RefCell<VecDeque<Decoded>>,
        /// `start` throws with this message.
        pub start_error: RefCell<Option<String>>,
        /// `createBuffer` throws with this message.
        pub create_error: RefCell<Option<String>>,
        handlers: RefCell<Vec<StateHandler>>,
    }

    impl FakeAudioContext {
        fn next_label(&self) -> String {
            self.counter.set(self.counter.get() + 1);
            format!("buffer#{}", self.counter.get())
        }

        /// The browser changes the state of the context, and the `statechange` listeners run.
        pub fn set_state(&self, state: &str) {
            *self.state.borrow_mut() = state.to_owned();
            let handlers: Vec<_> = self
                .handlers
                .borrow()
                .iter()
                .filter(|(live, _)| live.get())
                .map(|(_, handler)| Rc::clone(handler))
                .collect();
            for handler in handlers {
                handler();
            }
        }
    }

    struct FakeStateListener {
        live: Rc<Cell<bool>>,
    }

    impl Drop for FakeStateListener {
        fn drop(&mut self) {
            self.live.set(false);
        }
    }

    impl AudioContext for FakeAudioContext {
        fn state(&self) -> String {
            self.state.borrow().clone()
        }

        fn sample_rate(&self) -> f64 {
            self.sample_rate.get()
        }

        fn resume(&self) -> LocalFuture<Result<(), WebError>> {
            self.trace.push(json!({"e": "audio", "op": "resume"}));
            let mode = self.resume.borrow().clone();
            match mode {
                Resume::Runs => {
                    self.set_state("running");
                    resolved(Ok(()))
                }
                Resume::Stays => resolved(Ok(())),
                Resume::Throws(message) => resolved(Err(WebError::Js(message))),
                Resume::Hangs => Box::pin(std::future::pending()),
            }
        }

        fn decode(&self, bytes: &[u8]) -> LocalFuture<Result<Rc<dyn Buffer>, WebError>> {
            self.trace
                .push(json!({"e": "audio", "op": "decode", "bytes": bytes.len()}));
            let answer = {
                let mut script = self.decode.borrow_mut();
                if script.len() > 1 {
                    script.pop_front()
                } else {
                    script.front().cloned()
                }
            };
            let result = match answer {
                Some(Decoded::Seconds(duration)) => Ok(Rc::new(FakeBuffer {
                    label: self.next_label(),
                    duration,
                }) as Rc<dyn Buffer>),
                Some(Decoded::Fails(message)) => Err(WebError::Js(message)),
                None => Err(WebError::Js("no answer was scripted".to_owned())),
            };
            resolved(result)
        }

        fn create_buffer(
            &self,
            samples: &[f32],
            sample_rate: f64,
        ) -> Result<Rc<dyn Buffer>, WebError> {
            if let Some(message) = self.create_error.borrow().clone() {
                return Err(WebError::Js(message));
            }
            self.trace.push(json!({
                "e": "audio",
                "op": "create_buffer",
                "length": samples.len(),
                "rate": number(sample_rate),
            }));
            Ok(Rc::new(FakeBuffer {
                label: self.next_label(),
                duration: 0.22,
            }))
        }

        fn play(&self, buffer: &dyn Buffer, volume: f64) -> Result<(), WebError> {
            let label = buffer
                .as_any()
                .downcast_ref::<FakeBuffer>()
                .map_or_else(String::new, |buffer| buffer.label.clone());
            finite(volume)?;
            if let Some(message) = self.start_error.borrow().clone() {
                return Err(WebError::Js(message));
            }
            self.trace.push(json!({
                "e": "audio",
                "op": "start",
                "buffer": label,
                "gain": number(volume),
            }));
            Ok(())
        }

        fn on_state_change(&self, handler: Rc<dyn Fn()>) -> Result<Box<dyn Any>, WebError> {
            self.trace
                .push(json!({"e": "audio", "op": "on_state_change"}));
            let live = Rc::new(Cell::new(true));
            self.handlers.borrow_mut().push((Rc::clone(&live), handler));
            Ok(Box::new(FakeStateListener { live }))
        }
    }

    /// What `new Audio(url)` and `play()` do.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Element {
        Plays,
        /// The constructor or the volume setter throws.
        Throws(String),
        /// `play()` returns a promise that rejects.
        Rejects(String),
    }

    pub struct FakeAudioHost {
        pub trace: Trace,
        counter: Rc<Cell<u32>>,
        /// The context that `create_context` hands out. `None` is a browser with no Web Audio.
        pub context: RefCell<Option<Rc<FakeAudioContext>>>,
        /// The constructor throws with this message.
        pub create_error: RefCell<Option<String>>,
        /// The answer of `fetch`: the bytes, or the message of the error.
        pub fetch: RefCell<Result<Vec<u8>, String>>,
        pub element: RefCell<Element>,
    }

    impl FakeAudioHost {
        pub fn new(trace: Trace) -> Self {
            Self {
                trace,
                counter: Rc::default(),
                context: RefCell::new(None),
                create_error: RefCell::new(None),
                fetch: RefCell::new(Ok(vec![0; 4])),
                element: RefCell::new(Element::Plays),
            }
        }

        /// A context that the host will hand out, in this state, with decodes that give one
        /// buffer of half a second.
        pub fn with_context(&self, state: &str) -> Rc<FakeAudioContext> {
            let context = Rc::new(FakeAudioContext {
                trace: self.trace.clone(),
                counter: Rc::clone(&self.counter),
                state: RefCell::new(state.to_owned()),
                sample_rate: Cell::new(48_000.0),
                resume: RefCell::new(Resume::Runs),
                decode: RefCell::new(VecDeque::from([Decoded::Seconds(0.5)])),
                start_error: RefCell::new(None),
                create_error: RefCell::new(None),
                handlers: RefCell::default(),
            });
            *self.context.borrow_mut() = Some(Rc::clone(&context));
            context
        }
    }

    impl AudioHost for FakeAudioHost {
        fn create_context(&self) -> Result<Option<Rc<dyn AudioContext>>, WebError> {
            if let Some(message) = self.create_error.borrow().clone() {
                return Err(WebError::Js(message));
            }
            let context = self.context.borrow().clone();
            if context.is_some() {
                self.trace.push(json!({"e": "audio", "op": "create"}));
            }
            Ok(context.map(|context| context as Rc<dyn AudioContext>))
        }

        fn fetch_bytes(&self, url: &str) -> LocalFuture<Result<Vec<u8>, WebError>> {
            self.trace.push(json!({"e": "fetch", "url": url}));
            let result = self.fetch.borrow().clone().map_err(WebError::Js);
            resolved(result)
        }

        fn play_element(
            &self,
            url: &str,
            volume: f64,
        ) -> Result<LocalFuture<Result<(), WebError>>, WebError> {
            let element = self.element.borrow().clone();
            if let Element::Throws(message) = element {
                return Err(WebError::Js(message));
            }
            finite(volume)?;
            self.trace
                .push(json!({"e": "audio", "op": "element", "url": url, "volume": number(volume)}));
            self.trace.push(json!({"e": "audio", "op": "play"}));
            let result = match element {
                Element::Rejects(message) => Err(WebError::Js(message)),
                _ => Ok(()),
            };
            Ok(resolved(result))
        }
    }

    /// A chosen file, as a test sets it.
    #[derive(Debug, Clone)]
    pub struct FakeFile {
        pub name: String,
        pub mime: String,
        pub size: f64,
        /// What `readAsDataURL` gives, or the message of the error.
        pub data_uri: Result<String, String>,
    }

    impl SoundFile for FakeFile {
        fn name(&self) -> String {
            self.name.clone()
        }

        fn mime(&self) -> String {
            self.mime.clone()
        }

        fn size(&self) -> f64 {
            self.size
        }

        fn read_data_uri(&self) -> LocalFuture<Result<String, WebError>> {
            let result = self.data_uri.clone().map_err(WebError::Js);
            resolved(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use serde_json::json;

    use super::doubles::{Decoded, FakeAudioHost, Resume};
    use super::*;
    use crate::notify::doubles::Trace;

    /// Poll twice: a double answers on the second poll, like a promise that has settled.
    fn poll<T>(future: &mut LocalFuture<T>) -> Poll<T> {
        let mut context = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Pending => future.as_mut().poll(&mut context),
            ready => ready,
        }
    }

    #[test]
    fn a_host_without_a_context_says_so() {
        let host = FakeAudioHost::new(Trace::default());
        assert!(matches!(host.create_context(), Ok(None)));
    }

    #[test]
    fn a_resume_that_runs_moves_the_state_and_tells_the_listeners() {
        let trace = Trace::default();
        let host = FakeAudioHost::new(trace.clone());
        let fake = host.with_context("suspended");
        let context = host
            .create_context()
            .expect("the fake makes a context")
            .expect("one is set");
        let heard = Rc::new(std::cell::Cell::new(0));
        let counter = Rc::clone(&heard);
        let guard = context
            .on_state_change(Rc::new(move || counter.set(counter.get() + 1)))
            .expect("the fake listens");

        let mut resumed = context.resume();
        assert!(matches!(poll(&mut resumed), Poll::Ready(Ok(()))));
        assert_eq!(context.state(), "running");
        assert_eq!(heard.get(), 1);

        drop(guard);
        fake.set_state("interrupted");
        assert_eq!(heard.get(), 1, "a dropped guard stops the handler");
    }

    #[test]
    fn a_context_that_waits_for_a_gesture_never_answers() {
        let host = FakeAudioHost::new(Trace::default());
        let fake = host.with_context("suspended");
        *fake.resume.borrow_mut() = Resume::Hangs;
        let mut resumed = fake.resume();
        assert!(poll(&mut resumed).is_pending());
        assert_eq!(fake.state(), "suspended");
    }

    #[test]
    fn decodes_follow_the_script_and_the_last_answer_repeats() {
        let trace = Trace::default();
        let host = FakeAudioHost::new(trace.clone());
        let fake = host.with_context("running");
        *fake.decode.borrow_mut() =
            [Decoded::Seconds(1.5), Decoded::Fails("bad data".into())].into();

        let mut first = fake.decode(&[1, 2, 3]);
        let Poll::Ready(Ok(buffer)) = poll(&mut first) else {
            panic!("the first decode is scripted to work");
        };
        assert_eq!(buffer.duration(), 1.5);
        for _ in 0..2 {
            let mut next = fake.decode(&[9]);
            assert!(matches!(poll(&mut next), Poll::Ready(Err(_))));
        }
        assert_eq!(
            trace.since(0)[0],
            json!({"e": "audio", "op": "decode", "bytes": 3})
        );
    }

    #[test]
    fn the_labels_of_buffers_count_what_the_world_made() {
        let host = FakeAudioHost::new(Trace::default());
        let fake = host.with_context("running");
        let created = fake.create_buffer(&[0.0; 4], 48_000.0).expect("created");
        let mut decoded = fake.decode(&[1]);
        let Poll::Ready(Ok(decoded)) = poll(&mut decoded) else {
            panic!("the decode is scripted to work");
        };
        let label = |buffer: &Rc<dyn Buffer>| {
            buffer
                .as_any()
                .downcast_ref::<doubles::FakeBuffer>()
                .map(|buffer| buffer.label.clone())
        };
        assert_eq!(label(&created).as_deref(), Some("buffer#1"));
        assert_eq!(label(&decoded).as_deref(), Some("buffer#2"));
    }
}
