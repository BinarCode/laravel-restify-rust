//! Writing the import's files: each path checked to stay inside the application, and every file
//! written or none.
//!
//! The paths come from the manifest's names, which are untrusted. Each name is made safe where the
//! path is built (`names::ident`), and [`inside`] checks every path again here, so a path that
//! slipped through can't write outside the application.

use std::path::{Component, Path, PathBuf};

/// The file at `path` inside `base`. Refuses a path that is absolute, has a `..` or another
/// component that isn't a plain name, or leads outside `base` through a symbolic link.
pub(crate) fn inside(base: &Path, path: &str) -> laravel::Result<PathBuf> {
    let refuse = |why: &str| {
        laravel::Error::msg(format!(
            "Nothing was written. The import would write `{}`, which {why}. The manifest names something \
             it can't: export it again with `php artisan restify:export`, and don't edit it by hand.",
            path.escape_debug()
        ))
    };
    let relative = Path::new(path);
    if path.is_empty() || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        return Err(refuse("isn't a plain path inside the application"));
    }

    // A folder already there may be a symbolic link: the deepest one that exists must still be
    // inside the application.
    let target = base.join(relative);
    let root = base.canonicalize()?;
    let existing = target.ancestors().find(|ancestor| ancestor.exists()).unwrap_or(base);
    if !existing.canonicalize()?.starts_with(&root) {
        return Err(refuse("is outside the application's folder"));
    }
    Ok(target)
}

/// Writes every file, or none: each one first goes to a temporary file next to it, and only once
/// all of them are written does each take its place. When a step fails, the files already moved
/// get their old contents back, and the new files and folders are removed. `files` holds each
/// file's path inside `base` and its new contents.
pub(crate) fn write_all(base: &Path, files: &[(&str, &str)]) -> laravel::Result<()> {
    let mut steps = Vec::new();
    for (path, _) in files {
        steps.push(Step::new(inside(base, path)?));
    }

    let result = (|| -> std::io::Result<()> {
        for (step, (_, contents)) in steps.iter_mut().zip(files) {
            step.stage(contents)?;
        }
        for step in &mut steps {
            step.commit()?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for step in steps.iter_mut().rev() {
            step.undo();
        }
        return Err(laravel::Error::msg(format!(
            "Nothing was written: {error}. The application's files are as they were before the import. Fix the \
             cause, such as a folder you can't write to, then run the import again."
        )));
    }
    Ok(())
}

/// One file of [`write_all`]: what was there, so it can be put back.
struct Step {
    target: PathBuf,
    staged: PathBuf,
    /// The file's contents before the import, or `None` when it is new.
    before: Option<Vec<u8>>,
    /// The folders this step created, deepest first.
    created: Vec<PathBuf>,
    committed: bool,
}

impl Step {
    fn new(target: PathBuf) -> Self {
        let mut staged = target.clone().into_os_string();
        staged.push(".restify-import");
        Self {
            before: std::fs::read(&target).ok(),
            staged: staged.into(),
            target,
            created: Vec::new(),
            committed: false,
        }
    }

    /// Writes the new contents next to the target, creating its folders.
    fn stage(&mut self, contents: &str) -> std::io::Result<()> {
        if let Some(parent) = self.target.parent() {
            self.created = parent
                .ancestors()
                .take_while(|folder| !folder.exists())
                .map(Path::to_path_buf)
                .collect();
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.staged, contents)
    }

    /// Moves the new contents into place.
    fn commit(&mut self) -> std::io::Result<()> {
        std::fs::rename(&self.staged, &self.target)?;
        self.committed = true;
        Ok(())
    }

    /// Puts back what was there before this step. Best effort: it runs after another error, which
    /// is the one reported.
    fn undo(&mut self) {
        let _ = std::fs::remove_file(&self.staged);
        if self.committed {
            let _ = match &self.before {
                Some(contents) => std::fs::write(&self.target, contents),
                None => std::fs::remove_file(&self.target),
            };
        }
        for folder in &self.created {
            let _ = std::fs::remove_dir(folder);
        }
    }
}
