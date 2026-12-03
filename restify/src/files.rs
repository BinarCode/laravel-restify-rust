//! File and image fields: how a [`Field::file`](crate::Field::file) stores an upload, shows it,
//! and removes it, as Restify for PHP's `File` and `Image` fields do.
//!
//! The upload itself is a field of the repository's input struct, of type `UploadedFile`, so the
//! framework reads it from the `multipart/form-data` body and checks its rules. This module only
//! moves it to a disk of `laravel::storage` and writes the columns. The writes, the delete and
//! `DELETE /{repository}/{id}/field/{field}` call it.

use laravel::http::UploadedFile;
use laravel::model::{Column, CreateBuilder, Model, UpdateBuilder};
use laravel::storage::{self, Disk, InvalidPath};
use serde_json::{Map, Value};

use crate::definition::Definition;
use crate::field::Field;
use crate::repository::Repository;
use crate::schema::Schema;

/// What a response shows for a file field's stored path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// The path itself: `Field::file`.
    Path,
    /// The file's URL on the disk, whether or not the file exists: `show_url`.
    Url,
    /// The file's URL while the file exists, else `null`: `Field::image`, as PHP's `Image`.
    Image,
}

/// How a file field stores its upload, and which columns it writes.
pub(crate) struct Upload<M> {
    /// The column that holds the file's path on the disk.
    column: Column<M, Option<String>>,
    /// What a response shows for the stored path.
    shown: Shown,
    disk: &'static str,
    /// The folder on the disk, without slashes around it. Empty for the disk's root.
    path: &'static str,
    store_as: Option<&'static str>,
    original_name: Option<Column<M, Option<String>>>,
    size: Option<Column<M, Option<i64>>>,
    /// Whether a new upload, and deleting the model, delete the old file.
    pub(crate) prunable: bool,
    /// Whether clients may remove the file with `DELETE /{repository}/{id}/field/{field}`.
    pub(crate) deletable: bool,
}

/// A file that a write replaced or cleared. It is deleted only after that write succeeded, so a
/// failed write never leaves a row pointing at a missing file.
pub(crate) struct Leftover {
    disk: &'static str,
    path: String,
}

/// Deletes the files that a write, now done, replaced or cleared. A path the disk can't hold, such
/// as a URL, names no file there, as in PHP.
pub(crate) async fn delete(leftovers: Vec<Leftover>) -> laravel::Result<()> {
    for leftover in leftovers {
        match storage::disk(leftover.disk)?.delete(&leftover.path).await {
            Err(error) if error.is::<InvalidPath>() => {}
            other => other?,
        }
    }

    Ok(())
}

/// What an upload wrote: the path, the name the client gave the file, and its size in bytes.
/// All `None` clears the columns.
#[derive(Default)]
pub(crate) struct Stored {
    path: Option<String>,
    name: Option<String>,
    size: Option<i64>,
}

impl<M> Upload<M> {
    fn disk_handle(&self) -> laravel::Result<Disk> {
        storage::disk(self.disk)
    }

    /// Returns the value a response shows for the stored `path`.
    ///
    /// An image shows the disk's URL while the file exists, and `null` otherwise, so that a field's
    /// `default` shows instead, as PHP's `Image` does. A field with [`show_url`](Self::show_url)
    /// shows the URL whether or not the file exists. Any other field shows the path.
    pub(crate) async fn show(&self, path: &str) -> laravel::Result<Value> {
        if self.shown == Shown::Path {
            return Ok(Value::String(path.to_owned()));
        }
        let disk = self.disk_handle()?;
        if self.shown == Shown::Image {
            match disk.exists(path).await {
                Ok(true) => {}
                Ok(false) => return Ok(Value::Null),
                Err(error) if error.is::<InvalidPath>() => return Ok(Value::Null),
                Err(error) => return Err(error),
            }
        }

        Ok(Value::String(disk.url(path).await?))
    }
}

impl<M: Model> Upload<M> {
    pub(crate) fn new(column: Column<M, Option<String>>, shown: Shown) -> Self {
        Self {
            column,
            shown,
            disk: "public",
            path: "",
            store_as: None,
            original_name: None,
            size: None,
            prunable: false,
            deletable: true,
        }
    }

    pub(crate) fn disk(&mut self, name: &'static str) {
        self.disk = name;
    }

    pub(crate) fn path(&mut self, path: &'static str) {
        self.path = path.trim_matches('/');
    }

    pub(crate) fn store_as(&mut self, name: &'static str) {
        self.store_as = Some(name);
    }

    pub(crate) fn original_name(&mut self, column: Column<M, Option<String>>) {
        self.original_name = Some(column);
    }

    pub(crate) fn size(&mut self, column: Column<M, Option<i64>>) {
        self.size = Some(column);
    }

    /// Shows the URL instead of the path. An image already shows its URL, while the file exists.
    pub(crate) fn show_url(&mut self) {
        if self.shown == Shown::Path {
            self.shown = Shown::Url;
        }
    }

    /// The name of the input's key and of the column: the field's column.
    pub(crate) fn key(&self) -> &'static str {
        self.column.name()
    }

    /// The path the model holds, when it holds one.
    fn current<'m>(&self, model: &'m M) -> Option<&'m str> {
        crate::model::read(&self.column, model)
            .as_deref()
            .filter(|path| !path.is_empty())
    }

    /// Copies the upload to the disk, under a random name or the `store_as` name, and returns what
    /// the columns get.
    ///
    /// A `store_as` name without an extension gets the one the file's content has, such as `png`,
    /// as the random name does. Restify for PHP takes the extension of the client's file name
    /// instead, so a client could have a file stored as `.html`.
    async fn store(&self, file: &UploadedFile) -> laravel::Result<Stored> {
        let disk = self.disk_handle()?;
        let path = match self.store_as {
            None => disk.put_file(self.path, file).await?,
            Some(name) => {
                let mut name = name.to_owned();
                if let Some(extension) = file.extension()
                    && !name.to_lowercase().ends_with(&format!(".{}", extension.to_lowercase()))
                {
                    name = format!("{name}.{extension}");
                }
                disk.put_file_as(self.path, file, &name).await?
            }
        };

        Ok(Stored {
            path: Some(path),
            name: Some(file.client_name().to_owned()),
            size: Some(i64::try_from(file.size()).unwrap_or(i64::MAX)),
        })
    }

    /// Returns the model's file, to delete once the database no longer points at it.
    fn leftover(&self, model: &M) -> Option<Leftover> {
        self.current(model).map(|path| Leftover {
            disk: self.disk,
            path: path.to_owned(),
        })
    }

    fn fill_create(&self, create: CreateBuilder<M>, stored: Stored) -> CreateBuilder<M> {
        let mut create = create.set(self.column, stored.path);
        if let Some(column) = self.original_name {
            create = create.set(column, stored.name);
        }
        if let Some(column) = self.size {
            create = create.set(column, stored.size);
        }
        create
    }

    fn fill_update<'a>(&self, update: UpdateBuilder<'a, M>, stored: Stored) -> UpdateBuilder<'a, M> {
        let mut update = update.set(self.column, stored.path);
        if let Some(column) = self.original_name {
            update = update.set(column, stored.name);
        }
        if let Some(column) = self.size {
            update = update.set(column, stored.size);
        }
        update
    }
}

/// The file fields of a repository.
fn uploads<R: Repository>(definition: &Definition<R>) -> impl Iterator<Item = &Upload<R::Model>> {
    definition.fields.iter().filter_map(|field| field.upload.as_ref())
}

/// Stores each file the input holds for a file field whose key the request may write, and returns
/// what each one wrote. `sent` holds those keys: [`with_uploads`] added them before the field
/// gates ran. On an update, a prunable field's old file, the one `current` holds, is added to
/// `replaced`, to delete after the update, where PHP deletes it before.
async fn store_all<'d, R: Repository, T: Schema>(
    definition: &'d Definition<R>,
    input: &T,
    sent: &mut Map<String, Value>,
    current: Option<&R::Model>,
    replaced: &mut Vec<Leftover>,
) -> laravel::Result<Vec<(&'d Upload<R::Model>, Stored)>> {
    let mut stored = Vec::new();

    for upload in uploads(definition) {
        let key = upload.key();
        let (true, Some(file)) = (sent.contains_key(key), input.upload(key)) else {
            continue;
        };
        let written = upload.store(file).await?;
        // A `store_as` name writes the new file where the old one was, so there is nothing to
        // delete then.
        if let Some(model) = current
            && upload.prunable
        {
            replaced.extend(
                upload
                    .leftover(model)
                    .filter(|old| written.path.as_deref() != Some(old.path.as_str())),
            );
        }
        sent.insert(key.to_owned(), written.path.clone().map_or(Value::Null, Value::String));
        stored.push((upload, written));
    }

    Ok(stored)
}

/// Adds to `sent` the key of each file field whose upload the input holds, so the field gates see
/// it as sent, as PHP's `hasFile` does.
pub(crate) fn with_uploads<R: Repository, T: Schema>(
    definition: &Definition<R>,
    input: &T,
    sent: &mut Map<String, Value>,
) {
    for upload in uploads(definition) {
        if input.upload(upload.key()).is_some() {
            sent.entry(upload.key()).or_insert(Value::Null);
        }
    }
}

/// Stores the uploads of a create, and sets their columns on it.
pub(crate) async fn create<R: Repository>(
    definition: &Definition<R>,
    input: &R::Store,
    sent: &mut Map<String, Value>,
    mut create: CreateBuilder<R::Model>,
) -> laravel::Result<CreateBuilder<R::Model>> {
    for (upload, stored) in store_all(definition, input, sent, None, &mut Vec::new()).await? {
        create = upload.fill_create(create, stored);
    }

    Ok(create)
}

/// Stores the uploads of an update and sets their columns on it. Returns the update, and the old
/// files of the prunable fields it replaces, which [`delete`] removes once the update is saved.
pub(crate) async fn update<'a, R: Repository>(
    definition: &Definition<R>,
    input: &R::Update,
    sent: &mut Map<String, Value>,
    current: &R::Model,
    mut update: UpdateBuilder<'a, R::Model>,
) -> laravel::Result<(UpdateBuilder<'a, R::Model>, Vec<Leftover>)> {
    let mut replaced = Vec::new();
    for (upload, stored) in store_all(definition, input, sent, Some(current), &mut replaced).await? {
        update = upload.fill_update(update, stored);
    }

    Ok((update, replaced))
}

/// Clears the columns of the model's prunable file fields, before the model is deleted, as PHP's
/// `DeleteField::pruneFields` does. A soft-deleted model keeps the cleared columns. Returns their
/// files, which [`delete`] removes once the model is deleted. PHP deletes them first.
pub(crate) async fn prune<R: Repository>(
    definition: &Definition<R>,
    model: &mut R::Model,
) -> laravel::Result<Vec<Leftover>> {
    let pruned: Vec<&Upload<R::Model>> = uploads(definition)
        .filter(|upload| upload.prunable && upload.current(model).is_some())
        .collect();
    if pruned.is_empty() {
        return Ok(Vec::new());
    }

    let leftovers = pruned.iter().filter_map(|upload| upload.leftover(model)).collect();
    let mut update = UpdateBuilder::new(model);
    for upload in pruned {
        update = upload.fill_update(update, Stored::default());
    }
    update.await?;

    Ok(leftovers)
}

/// Returns the deletable file field named `name`, for `DELETE /{repository}/{id}/field/{field}`,
/// or `None` when the repository has none.
pub(crate) fn deletable<'d, R: Repository>(definition: &'d Definition<R>, name: &str) -> Option<&'d Field<R::Model>> {
    definition.fields.iter().find(|field| {
        field
            .upload
            .as_ref()
            .is_some_and(|upload| upload.deletable && upload.key() == name)
    })
}

/// Clears the columns of `field`, a file field, then deletes its file, for
/// `DELETE /{repository}/{id}/field/{field}`.
pub(crate) async fn remove<M: Model>(field: &Field<M>, model: &mut M) -> laravel::Result<()> {
    let Some(upload) = &field.upload else {
        return Ok(());
    };

    let leftover = upload.leftover(model);
    upload.fill_update(UpdateBuilder::new(model), Stored::default()).await?;

    delete(leftover.into_iter().collect()).await
}
