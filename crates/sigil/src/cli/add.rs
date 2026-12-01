use std::error::Error;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use sigil_core::{Note, Paths, Source, Store, Tag, hint};

/// Save a note and print its path. Takes the text as arguments, or from stdin when there are none.
#[derive(Args)]
pub struct Add {
    /// The note's text. Several arguments join with spaces. Stdin is saved byte for byte.
    text: Vec<String>,
    /// Tag the note, with or without the `#`. Repeat for more tags. A `#tag` in the text
    /// tags the note too.
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<Tag>,
    /// Who wrote it: cli, panel, hook:<id>, agent:<agent>:<session> or ingest:<tool>:<session>.
    #[arg(long, default_value = "cli")]
    source: Source,
}

impl Add {
    pub fn run(self) -> ExitCode {
        match self.save() {
            Ok(path) => {
                println!("{}", path.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("sigil add: {error}");
                ExitCode::FAILURE
            }
        }
    }

    fn save(self) -> Result<PathBuf, Box<dyn Error>> {
        let body = if self.text.is_empty() {
            read_stdin()?
        } else {
            self.text.join(" ")
        };
        if body.trim().is_empty() {
            return Err("nothing to save, the text is empty".into());
        }
        let paths = Paths::resolve()?;
        paths.ensure()?;
        let inline = hint::infer(&body).tags;
        let mut note = Note::new(body, self.source);
        for tag in self.tags.into_iter().chain(inline) {
            if !note.tags.contains(&tag) {
                note.tags.push(tag);
            }
        }
        let home = paths.home.clone();
        let path = Store::new(paths).commit(&note)?;
        Ok(path.strip_prefix(&home).map(PathBuf::from).unwrap_or(path))
    }
}

fn read_stdin() -> Result<String, Box<dyn Error>> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err("give the text as arguments or pipe it in".into());
    }
    let mut bytes = Vec::new();
    stdin.read_to_end(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| "stdin is not UTF-8 text".into())
}
