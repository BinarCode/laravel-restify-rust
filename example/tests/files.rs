//! File and image fields: what an upload writes to the disk, and what replaces or removes it.
//!
//! Each test fakes the `public` disk first, so the files go to a temporary folder that is removed
//! when the test ends.

mod common;

use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::Value;

const PDF: &[u8] = include_bytes!("../../oracle/files/small.pdf");
const PNG: &[u8] = include_bytes!("../../oracle/files/photo.png");

fn pdf(name: &str) -> Attachment {
    Attachment::from_data(PDF.to_vec(), name)
}

/// The attribute `name` of the document in a response.
fn attribute(body: &Value, name: &str) -> String {
    body["data"]["attributes"][name].as_str().unwrap_or_default().to_owned()
}

#[laravel::test]
async fn an_upload_is_stored_and_a_new_one_replaces_it(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;

    // The file gets a random name in the field's folder, and its original name and size are kept.
    let created = app
        .post("/api/restify/documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Report" }))
        .attach("attachment", pdf("report.pdf"))
        .await;
    created
        .assert_created()
        .assert_json_path("data.attributes.attachment_name", "report.pdf")
        .assert_json_path("data.attributes.attachment_size", PDF.len());
    let first = attribute(&created.json(), "attachment");
    assert!(first.starts_with("documents/") && first.ends_with(".pdf"), "{first}");
    disk.assert_contents(&first, PDF).await;
    let id = created.json()["data"]["id"].as_str().unwrap_or_default().to_owned();

    // `POST /{id}` with a file replaces it. The field is prunable, so the old file is deleted.
    let updated = app
        .post(format!("/api/restify/documents/{id}"))
        .acting_as(&taylor)
        .form(json!({ "title": "Report v2" }))
        .attach("attachment", pdf("v2.pdf"))
        .await;
    updated
        .assert_ok()
        .assert_json_path("data.attributes.attachment_name", "v2.pdf");
    let second = attribute(&updated.json(), "attachment");
    disk.assert_missing(&first).await;
    disk.assert_exists(&second).await;

    // `PATCH` reads only a JSON body, as in Restify for PHP, so a form changes nothing.
    app.patch(format!("/api/restify/documents/{id}"))
        .acting_as(&taylor)
        .form(json!({ "title": "Patched" }))
        .attach("attachment", pdf("patched.pdf"))
        .await
        .assert_ok()
        .assert_json_path("data.attributes.title", "Report v2")
        .assert_json_path("data.attributes.attachment", second.as_str());
    disk.assert_exists(&second).await;

    Ok(())
}

#[laravel::test]
async fn an_image_is_stored_under_its_fixed_name_and_shown_as_its_url(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;

    // `store_as("cover")` adds the extension of the content: a PNG is stored as `covers/cover.png`.
    let created = app
        .post("/api/restify/documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Poster" }))
        .attach("cover", Attachment::from_data(PNG.to_vec(), "poster.png"))
        .await;
    created.assert_created();
    disk.assert_exists("covers/cover.png").await;
    assert!(attribute(&created.json(), "cover").ends_with("/storage/covers/cover.png"));

    // An image that isn't on the disk shows as `null`.
    disk.delete("covers/cover.png").await?;
    let id = created.json()["data"]["id"].as_str().unwrap_or_default().to_owned();
    app.get(format!("/api/restify/documents/{id}"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.attributes.cover", Value::Null);

    // The `image` rule checks the bytes, not the name.
    app.post("/api/restify/documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Not an image" }))
        .attach("cover", pdf("cover.png"))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.cover.0", "The cover field must be an image.");

    // Text in place of a file, as a JSON body or an MCP tool's arguments send it, is refused.
    app.post("/api/restify/documents")
        .acting_as(&taylor)
        .json(json!({ "title": "Link", "cover": "https://example.com/poster.png", "source": "notes.txt" }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.cover.0", "The cover field must be an image.")
        .assert_json_path("errors.source.0", "The source field is invalid.");

    Ok(())
}

#[laravel::test]
async fn a_file_is_removed_with_its_field_or_its_model(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;
    let abigail = common::user("Abigail").await?;

    let created = app
        .post("/api/restify/documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Report" }))
        .attach("attachment", pdf("report.pdf"))
        .attach("cover", Attachment::from_data(PNG.to_vec(), "poster.png"))
        .await;
    let attachment = attribute(&created.json(), "attachment");
    let id = created.json()["data"]["id"].as_str().unwrap_or_default().to_owned();

    // Deleting one field's file needs the update permission.
    app.delete(format!("/api/restify/documents/{id}/field/cover"))
        .acting_as(&abigail)
        .await
        .assert_forbidden();
    disk.assert_exists("covers/cover.png").await;

    app.delete(format!("/api/restify/documents/{id}/field/cover"))
        .acting_as(&taylor)
        .await
        .assert_no_content();
    disk.assert_missing("covers/cover.png").await;
    app.assert_database_has("documents", json!({ "title": "Report", "cover": null }))
        .await;

    // The attachment is `deletable(false)`, and `title` isn't a file field.
    for field in ["attachment", "title"] {
        app.delete(format!("/api/restify/documents/{id}/field/{field}"))
            .acting_as(&taylor)
            .await
            .assert_not_found();
    }
    disk.assert_exists(&attachment).await;

    // Deleting the document deletes the files of its prunable fields.
    app.delete(format!("/api/restify/documents/{id}"))
        .acting_as(&taylor)
        .await
        .assert_no_content();
    disk.assert_missing(&attachment).await;

    Ok(())
}

#[laravel::test]
async fn a_fixed_name_takes_the_extension_of_the_content(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;

    // The bytes are a PNG image, whatever the client named the file.
    app.post("/api/restify/documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Poster" }))
        .attach("cover", Attachment::from_data(PNG.to_vec(), "poster.html"))
        .await
        .assert_created();
    disk.assert_exists("covers/cover.png").await;
    disk.assert_missing("covers/cover.html").await;

    Ok(())
}

/// Documents that anyone may change, whose cover nobody may change, and whose update fails for
/// the title `fail`.
struct GuardedDocuments;

impl restify::Repository for GuardedDocuments {
    type Model = app::models::Document;
    type Store = app::models::NewDocument;
    type Update = app::models::EditDocument;

    fn uri_key() -> String {
        "guarded-documents".to_owned()
    }

    fn fields() -> Vec<restify::Field<app::models::Document>> {
        use app::models::Document;

        vec![
            restify::Field::new(Document::title),
            restify::Field::file(Document::attachment).path("documents").prunable(),
            restify::Field::image(Document::cover)
                .path("covers")
                .store_as("cover")
                .can_update(false),
        ]
    }

    async fn updating<'a>(
        update: laravel::model::UpdateBuilder<'a, app::models::Document>,
        input: &app::models::EditDocument,
        _request: &Request,
    ) -> laravel::Result<laravel::model::UpdateBuilder<'a, app::models::Document>> {
        if input.title.present().is_some_and(|title| title == "fail") {
            return Err(laravel::abort_with(422, "This title can't be saved."));
        }

        Ok(update)
    }

    async fn authorize(
        _action: restify::Action,
        _request: &Request,
        _document: Option<&app::models::Document>,
    ) -> laravel::Result<()> {
        Ok(())
    }
}

fn guarded_documents() -> Application {
    app::testing::configure_with(app::restify().repository::<GuardedDocuments>()).create()
}

#[laravel::test(app = guarded_documents)]
async fn a_file_field_the_user_may_not_update_is_not_deleted(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;

    let created = app
        .post("/api/restify/guarded-documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Poster" }))
        .attach("cover", Attachment::from_data(PNG.to_vec(), "poster.png"))
        .await;
    created.assert_created();
    let id = created.json()["data"]["id"].as_str().unwrap_or_default().to_owned();

    // The cover's `can_update` refuses everyone, so its file can't be deleted either.
    app.delete(format!("/api/restify/guarded-documents/{id}/field/cover"))
        .acting_as(&taylor)
        .await
        .assert_forbidden();
    disk.assert_exists("covers/cover.png").await;

    Ok(())
}

#[laravel::test(app = guarded_documents)]
async fn a_failed_update_keeps_the_file_it_would_replace(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;

    let created = app
        .post("/api/restify/guarded-documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Report" }))
        .attach("attachment", pdf("report.pdf"))
        .await;
    created.assert_created();
    let first = attribute(&created.json(), "attachment");
    let id = created.json()["data"]["id"].as_str().unwrap_or_default().to_owned();

    // The update fails, so the row still points at the first file, which must still be there.
    app.post(format!("/api/restify/guarded-documents/{id}"))
        .acting_as(&taylor)
        .form(json!({ "title": "fail" }))
        .attach("attachment", pdf("v2.pdf"))
        .await
        .assert_unprocessable();
    disk.assert_exists(&first).await;

    Ok(())
}

#[laravel::test]
async fn a_bulk_delete_keeps_the_files(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let taylor = common::admin("Taylor").await?;

    let created = app
        .post("/api/restify/documents")
        .acting_as(&taylor)
        .form(json!({ "title": "Report" }))
        .attach("attachment", pdf("report.pdf"))
        .await;
    let attachment = attribute(&created.json(), "attachment");
    let id = created.json()["data"]["id"].as_str().unwrap_or_default().to_owned();

    // As in Restify for PHP, only the single delete prunes.
    app.delete("/api/restify/documents/bulk/delete")
        .acting_as(&taylor)
        .json(json!([id]))
        .await
        .assert_ok();
    app.assert_database_count("documents", 0).await;
    disk.assert_exists(&attachment).await;

    Ok(())
}

/// The hook of `files.md`, "Storing the file yourself", compiled here so the guide stays true.
#[allow(dead_code)]
mod storing_the_file_yourself {
    use app::models::{Document, NewDocument};
    use laravel::model::CreateBuilder;
    use laravel::prelude::*;
    use laravel::validation::Sometimes;

    async fn creating(
        create: CreateBuilder<Document>,
        input: &NewDocument,
        _request: &Request,
    ) -> laravel::Result<CreateBuilder<Document>> {
        let Sometimes::Present(file) = &input.attachment else {
            return Ok(create);
        };
        let path = file.store("documents").disk("public").await?;

        Ok(create.set(Document::attachment, path))
    }
}
