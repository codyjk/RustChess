//! Writes the opening book as Rust code that the engine includes at compile time.

use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};

/// Reads the opening lines in `input_file`, and writes Rust code that builds the opening book to
/// `out`.
///
/// # Errors
///
/// Returns an error if `input_file` cannot be read or `out` cannot be written.
pub fn generate_opening_book(input_file: &str, out: &mut BufWriter<File>) -> std::io::Result<()> {
    let file = File::open(input_file)?;
    let reader = BufReader::new(file);

    writeln!(out, "\npub fn create_book() -> Book {{")?;
    writeln!(out, "    let mut book = Book::new();")?;

    for line in reader.lines() {
        let line = line?;
        let parts: Vec<&str> = line.split(": ").collect();
        if parts.len() == 2 {
            let name = parts[0];
            let moves = parts[1];
            writeln!(
                out,
                "    book.add_line(OpeningLine {{
        name: String::from(\"{name}\"),
        moves: String::from(\"{moves}\"),
    }});"
            )?;
        }
    }

    writeln!(out, "    book")?;
    writeln!(out, "}}")?;

    out.flush()?;
    Ok(())
}
