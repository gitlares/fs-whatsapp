//! Opens a local file whose opening must be seen to work, such as the log.
//!
//! `open::that_detached` reports success once a launcher starts, so a `.log`
//! file with no usable handler opened nothing and said nothing. Here each way
//! of opening is waited for, and a failure moves on to showing the file in
//! its folder, so the reader always ends up somewhere, or learns that nothing
//! worked.

use std::path::Path;

#[derive(Debug, PartialEq)]
pub enum RevealError {
    Missing,
    Other(String),
}

/// Opens the containing folder, selecting the file when the platform supports it.
pub fn show_in_folder(path: &Path) -> Result<(), RevealError> {
    match path.metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(RevealError::Missing);
        }
        Err(error) => return Err(RevealError::Other(error.to_string())),
        Ok(metadata) if !metadata.is_file() => {
            return Err(RevealError::Other("The file is unavailable".into()));
        }
        Ok(_) => {}
    }
    let result = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .status()
        .map_err(|error| error.to_string())
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(format!("open failed ({status})"))
            }
        });
    result
        .or_else(|error| {
            let folder = path.parent().ok_or(error)?;
            let result = open::that_detached(folder);
            result.map_err(|error| error.to_string())
        })
        .map_err(RevealError::Other)
}

/// Opens `path` in its default application or, failing that, shows it in its
/// folder. Blocks for up to a few seconds per attempt, so call it off the
/// interface thread. The error names the file, so the reader can go there,
/// and says it in `locale`.
pub fn open_or_reveal(locale: crate::i18n::Locale, path: &Path) -> Result<(), String> {
    first_success(&attempts(path)).map_err(|error| {
        // Filled in one pass: a path is put in as it is, even when a folder
        // of it reads like a placeholder.
        crate::a11y::fill(
            &crate::i18n::gettext(
                locale,
                "Could not open {path}: {error}. Open it from its folder instead.",
            ),
            &[
                ("path", &path.display().to_string()),
                ("error", error.as_str()),
            ],
        )
    })
}

type Attempt<'a> = Box<dyn Fn() -> Result<(), String> + 'a>;

/// Runs the attempts in order and stops at the first that works; if none
/// does, the last error explains why.
fn first_success(attempts: &[Attempt<'_>]) -> Result<(), String> {
    let mut last = String::from("no way to open files was found");
    for attempt in attempts {
        match attempt() {
            Ok(()) => return Ok(()),
            Err(error) => {
                log::warn!("an open attempt failed: {error}");
                last = error;
            }
        }
    }
    Err(last)
}

/// macOS's `open` reports a file nothing can open.
fn attempts(path: &Path) -> Vec<Attempt<'_>> {
    let mut attempts: Vec<Attempt<'_>> = vec![Box::new(move || {
        open::that(path).map_err(|error| error.to_string())
    })];
    if let Some(folder) = path.parent() {
        attempts.push(Box::new(move || {
            open::that(folder).map_err(|error| error.to_string())
        }));
    }
    attempts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_missing_attachment_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            show_in_folder(&dir.path().join("missing.pdf")),
            Err(RevealError::Missing)
        );
    }

    #[test]
    fn the_first_attempt_that_works_ends_the_chain() {
        let tried = Cell::new(0);
        let attempts: Vec<Attempt<'_>> = vec![
            Box::new(|| {
                tried.set(tried.get() + 1);
                Err("no handler".into())
            }),
            Box::new(|| {
                tried.set(tried.get() + 1);
                Ok(())
            }),
            Box::new(|| {
                tried.set(tried.get() + 1);
                Ok(())
            }),
        ];
        assert_eq!(first_success(&attempts), Ok(()));
        assert_eq!(tried.get(), 2, "the fallback ran and nothing after it");
    }

    #[test]
    fn when_nothing_works_the_last_reason_is_reported() {
        let attempts: Vec<Attempt<'_>> = vec![
            Box::new(|| Err("gio failed".into())),
            Box::new(|| Err("no file manager".into())),
        ];
        assert_eq!(first_success(&attempts), Err("no file manager".into()));
        assert!(first_success(&[]).is_err());
    }
}
