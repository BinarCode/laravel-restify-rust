use laravel::http::UploadedFile;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, Repository, Schema};

use crate::models::{is_admin, php};

/// A document with files: a PDF attachment, whose original name and size are kept too, a cover
/// image, a source and an appendix. Each column holds the file's path on the `public` disk.
#[model]
pub struct Document {
    pub id: i64,
    pub title: String,
    pub attachment: Option<String>,
    pub attachment_name: Option<String>,
    pub attachment_size: Option<i64>,
    pub cover: Option<String>,
    pub source: Option<String>,
    pub appendix: Option<String>,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,
}

/// What a client sends to create a document, as a `multipart/form-data` form. Each file is
/// `#[fill(skip)]`: the repository's file fields store it and write its columns.
#[laravel::input(fills = Document)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewDocument {
    /// The document's title.
    #[validate(required)]
    pub title: String,
    /// A PDF of at most 1 KB.
    #[fill(skip)]
    #[validate(mimes("pdf"), max_kilobytes(1))]
    pub attachment: Sometimes<UploadedFile>,
    /// Any file.
    #[fill(skip)]
    #[validate(file)]
    pub appendix: Sometimes<UploadedFile>,
    /// An image of at most 1 KB.
    #[fill(skip)]
    #[validate(image, max_kilobytes(1))]
    pub cover: Sometimes<UploadedFile>,
    /// Any file.
    #[fill(skip)]
    pub source: Sometimes<UploadedFile>,
}

/// What a client sends to change a document.
#[laravel::input(fills = Document)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditDocument {
    /// The document's title.
    #[validate(required)]
    pub title: Sometimes<String>,
    /// A PDF of at most 1 KB. It replaces the old one, which is deleted.
    #[fill(skip)]
    #[validate(mimes("pdf"), max_kilobytes(1))]
    pub attachment: Sometimes<UploadedFile>,
    /// Any file.
    #[fill(skip)]
    #[validate(file)]
    pub appendix: Sometimes<UploadedFile>,
    /// An image of at most 1 KB. It replaces the old one, which is deleted.
    #[fill(skip)]
    #[validate(image, max_kilobytes(1))]
    pub cover: Sometimes<UploadedFile>,
    /// Any file.
    #[fill(skip)]
    pub source: Sometimes<UploadedFile>,
}

pub struct DocumentRepository;

impl Repository for DocumentRepository {
    type Model = Document;
    type Store = NewDocument;
    type Update = EditDocument;

    /// The fields of Restify for PHP's oracle fixture (`php/tests/Oracle/App/Restify/DocumentRepository.php`).
    fn fields() -> Vec<Field<Document>> {
        vec![
            Field::new(Document::title),
            Field::file(Document::attachment)
                .path("documents")
                .store_original_name(Document::attachment_name)
                .store_size(Document::attachment_size)
                .prunable()
                .deletable(false),
            Field::file(Document::appendix),
            Field::new(Document::attachment_name),
            Field::new(Document::attachment_size),
            Field::image(Document::cover)
                .path("covers")
                .store_as("cover")
                .prunable(),
            Field::file(Document::source),
        ]
    }

    /// Anyone signed in reads and adds documents. Admins change and delete them, also in bulk.
    async fn authorize(action: Action, request: &Request, _document: Option<&Document>) -> laravel::Result<()> {
        let allowed = match action {
            Action::AllowRestify | Action::Index | Action::Show | Action::Store | Action::StoreBulk => true,
            Action::Update | Action::Delete | Action::DeleteBulk => is_admin(request).await?,
            _ => false,
        };

        if allowed { Ok(()) } else { Err(laravel::abort(403)) }
    }
}
