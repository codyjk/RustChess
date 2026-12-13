//! Build script of the `chess` package. It generates the Zobrist tables, magic tables, and opening
//! book in `OUT_DIR`.
//!
//! Cargo runs this script only when one of the `rerun-if-changed` inputs changes, or when the
//! script itself is compiled again. Each run writes all the files again, so the output always
//! agrees with the generators. The script writes each file to a temporary path and then renames
//! it, so a build that stops cannot leave a partial file.
//!
//! The random number generator has a fixed seed, so each build makes the same Zobrist keys and
//! magic numbers. Thus the search node count of `chess dev bench` is the same on each build.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::PathBuf;

use precompile::book::book_generator::generate_opening_book;
use precompile::magic::find_magics::find_and_write_all_magics;
use precompile::random_number_generator;
use precompile::zobrist::write_zobrist_tables;

/// Seed of the random number generator. A change to it changes the Zobrist keys and the magic
/// numbers, and thus the node counts of the search.
const RNG_SEED: u64 = 0x2545_F491_4F6C_DD1D;

/// Writes the generated file `file_name` in `OUT_DIR`.
///
/// # Panics
///
/// Panics if Cargo did not set `OUT_DIR`, or if the file cannot be written. The panic message
/// stops the build and shows the cause.
fn write_generated(file_name: &str, write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>) {
    let out_dir: PathBuf = std::env::var("OUT_DIR")
        .expect("Cargo sets OUT_DIR for build scripts")
        .into();
    let path = out_dir.join(file_name);
    let temp_path = out_dir.join(format!("{file_name}.tmp"));

    let file = File::create(&temp_path)
        .unwrap_or_else(|e| panic!("cannot create {}: {e}", temp_path.display()));
    let mut out = BufWriter::new(file);
    write(&mut out).unwrap_or_else(|e| panic!("cannot generate {file_name}: {e}"));
    out.into_inner()
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", temp_path.display()));
    fs::rename(&temp_path, &path)
        .unwrap_or_else(|e| panic!("cannot rename to {}: {e}", path.display()));
}

fn main() {
    println!("cargo:rerun-if-changed=precompile/src/main.rs");
    println!("cargo:rerun-if-changed=precompile/src/zobrist");
    println!("cargo:rerun-if-changed=precompile/src/magic");
    println!("cargo:rerun-if-changed=precompile/src/book");
    println!("cargo:rerun-if-changed=precompile/src/random_number_generator");
    println!("cargo:rerun-if-changed=precompile/data/opening_lines.txt");

    // The generators get their random numbers from the generator of this thread.
    random_number_generator::seed(RNG_SEED);

    // The order is part of the output: the Zobrist tables use the first random numbers, and the
    // magic search uses the numbers after them.
    write_generated("zobrist_table.rs", write_zobrist_tables);
    write_generated("magic_table.rs", find_and_write_all_magics);
    write_generated("opening_book.rs", |out| {
        generate_opening_book("precompile/data/opening_lines.txt", out)
    });
}
