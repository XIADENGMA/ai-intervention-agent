//! The browser side of the description. Only the WebAssembly build has it.

mod copy;
mod exports;
mod icons;
mod js;
mod marked;
mod math;
mod page;
mod prism;
mod probe;
mod surface;
mod zoom;

pub use page::init;
