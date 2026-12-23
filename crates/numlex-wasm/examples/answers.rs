//! Answers one request per line of the input, to compare this build of the
//! engine with the one in WebAssembly: `npm --prefix obsidian run compare`.

use std::io::{self, BufRead, Write};

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for request in io::stdin().lock().lines() {
        writeln!(out, "{}", numlex_wasm::answer(&request?))?;
    }
    out.flush()
}
