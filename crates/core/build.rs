//! Compile whole messages, including their plural choices, outside the app.

use sentences_build::{Folder, Schema, Sources, build, shared_terms};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=words");
    let sources = Sources {
        terms: vec![shared_terms()],
        folders: vec![Folder {
            path: "words/storage".into(),
            name: "storage".into(),
            schema: Schema::FromEnglish,
        }],
        names: Vec::new(),
    };
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    match build(&sources) {
        Ok(built) => std::fs::write(out.join("words.rs"), built.source()).unwrap(),
        Err(problems) => {
            for problem in problems {
                eprintln!("{problem}");
            }
            std::process::exit(1);
        }
    }
}
