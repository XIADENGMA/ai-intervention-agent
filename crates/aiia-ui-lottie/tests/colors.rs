//! The fill colour reaches the canvas as a string like the one that lottie-web writes.
//!
//! lottie-web builds `rgb(` + `Math.floor(channel * 255)` for each channel, and JavaScript prints
//! an integral number without a fraction or a sign on zero. The dark palette is the page's
//! inversion of each channel before that.

use aiia_ui_lottie::{Call, Item, Manager, Options, Palette, RecordingCanvas, parse};

fn animation(color: &str) -> String {
    format!(
        r#"{{
            "v": "5.12.1", "fr": 12, "ip": 0, "op": 12, "w": 100, "h": 100, "ddd": 0, "assets": [],
            "layers": [{{
                "ty": 4, "ind": 1, "nm": "square", "ip": 0, "op": 12, "st": 0, "sr": 1,
                "ks": {{
                    "o": {{"a": 0, "k": 100}}, "r": {{"a": 0, "k": 0}},
                    "p": {{"a": 0, "k": [50, 50, 0]}}, "a": {{"a": 0, "k": [0, 0, 0]}},
                    "s": {{"a": 0, "k": [100, 100, 100]}}
                }},
                "shapes": [{{
                    "ty": "gr",
                    "it": [
                        {{"ty": "sh", "ks": {{"a": 0, "k": {{
                            "c": true,
                            "v": [[0, 0], [10, 0], [10, 10], [0, 10]],
                            "i": [[0, 0], [0, 0], [0, 0], [0, 0]],
                            "o": [[0, 0], [0, 0], [0, 0], [0, 0]]
                        }}}}}},
                        {{"ty": "fl", "c": {{"a": 0, "k": {color}}}, "o": {{"a": 0, "k": 100}}}},
                        {{"ty": "tr", "o": {{"a": 0, "k": 100}}}}
                    ]
                }}]
            }}]
        }}"#
    )
}

fn fill_style(color: &str, palette: Palette) -> String {
    let parsed = parse(&animation(color), palette).expect("the file is supported");
    let mut manager = Manager::new();
    let options = Options {
        looping: false,
        autoplay: false,
    };
    let mut item = Item::load(
        parsed,
        RecordingCanvas::new(),
        1.0,
        (100.0, 100.0),
        options,
        &mut manager,
    );
    item.canvas_mut()
        .take()
        .into_iter()
        .find_map(|call| match call {
            Call::SetFillStyle(css) => Some(css),
            _ => None,
        })
        .expect("the square is filled")
}

#[test]
fn a_channel_prints_as_the_integer_that_lottie_web_prints() {
    // (colour of the file, light, dark)
    let table = [
        ("[1, 0, 0, 1]", "rgb(255,0,0)", "rgb(0,255,255)"),
        ("[0, 0, 0, 1]", "rgb(0,0,0)", "rgb(255,255,255)"),
        ("[1, 1, 1, 1]", "rgb(255,255,255)", "rgb(0,0,0)"),
        // 127.5, 63.75 and 191.25 round down.
        ("[0.5, 0.25, 0.75, 1]", "rgb(127,63,191)", "rgb(127,191,63)"),
        // JavaScript prints negative zero as 0.
        ("[-0.0, 0, 0, 1]", "rgb(0,0,0)", "rgb(255,255,255)"),
        // Values off the 0 to 1 scale keep their sign and go past 255. `Math.floor(-127.5)` is -128.
        (
            "[-0.5, 2, 0.5, 1]",
            "rgb(-128,510,127)",
            "rgb(382,-255,127)",
        ),
        // The channel is a 32-bit float before it is floored, as in lottie-web's typed array.
        ("[0.2, 0.4, 0.6, 1]", "rgb(51,102,153)", "rgb(204,153,102)"),
    ];
    for (color, light, dark) in table {
        assert_eq!(fill_style(color, Palette::Light), light, "light {color}");
        assert_eq!(fill_style(color, Palette::Dark), dark, "dark {color}");
    }
}

#[test]
fn a_channel_beyond_a_quintillion_is_held_there() {
    // lottie-web would print 2.5499999975697924e+32. No real file has such a channel, and printing
    // it in full would need the float formatting code, which is about 12 KB of WebAssembly. The
    // canvas reads both strings as the same colour, because CSS holds a channel to 255.
    assert_eq!(
        fill_style("[1e30, 0, 0, 1]", Palette::Light),
        "rgb(1000000000000000000,0,0)"
    );
}
