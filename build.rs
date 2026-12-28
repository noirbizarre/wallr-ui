//! Compiles the translations of `po/` into the binary.
//!
//! Built in rather than installed, so that the release binary, which is a
//! single file, is translated too.

use std::env;
use std::error::Error;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;

use polib::message::{CatalogMessageMutView, MessageView};
use polib::{mo_file, po_file};

fn main() -> Result<(), Box<dyn Error>> {
    // A directory is watched with everything in it, so a new language is seen.
    println!("cargo::rerun-if-changed=po");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let mut sources: Vec<_> = fs::read_dir("po")?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    sources.retain(|path| path.extension().is_some_and(|extension| extension == "po"));
    // The same sources must give the same binary.
    sources.sort();

    let mut table = String::from("const CATALOGS: &[(&str, &[u8])] = &[\n");
    for source in sources {
        let language = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or("a translation file name is not valid UTF-8")?;
        let mut catalog = po_file::parse(&source)?;
        for mut message in catalog.messages_mut() {
            // Left out, so that English is shown instead of nothing, or of a
            // guess that nobody has checked.
            if message.is_fuzzy() || !message.is_translated() {
                message.delete();
            }
        }
        let compiled = out.join(format!("{language}.mo"));
        mo_file::write(&catalog, &compiled)?;
        writeln!(
            table,
            "    ({language:?}, include_bytes!({:?})),",
            compiled.display().to_string()
        )?;
    }
    table.push_str("];\n");
    fs::write(out.join("catalogs.rs"), table)?;
    Ok(())
}
