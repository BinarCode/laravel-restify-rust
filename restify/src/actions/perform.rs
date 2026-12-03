//! Running the action or getter a request names, as Restify for PHP's `PerformActionController`,
//! `PerformRepositoryActionController` and the getter controllers do.

use laravel::db::{self, Builder};
use laravel::model::Model;
use laravel::prelude::*;
use laravel::stream::TryStreamExt;
use serde_json::Value;

use super::{Custom, Kind, Place, Reply, Run};
use crate::authorize;
use crate::definition::definition;
use crate::error;
use crate::ops::{self, Input, key_of_id};
use crate::query::{self, Params};
use crate::repository::{Action, Repository};

/// How many models an action on the list loads at a time to ask `can_run` about each: Restify for
/// PHP's `Action::$chunkCount`.
const CHUNK: u64 = 200;

/// The `repositories` of an index action's body: the ids it runs on, or `"all"`.
#[laravel::input]
#[validate(anyone)]
struct Selection {
    repositories: Option<Value>,
}

/// Runs the operation of `kind` whose key is `uri_key`, on the model with `key` when there is one,
/// and returns its answer.
///
/// The steps, as PHP runs them:
///
/// 1. The repository's `Action::AllowRestify`.
/// 2. With a `key`, the model, through `Repository::query`: a missing one answers `404`. Its show
///    policy is not asked, as PHP doesn't ask it.
/// 3. The operation among those listed there: `404` when none has the key, `403` when
///    `can_see` hides it.
/// 4. For an action on the list, `repositories`: `422` when it's missing. Each model it names
///    is asked `can_run`, loaded [`CHUNK`] at a time, and one refusal answers `403` before
///    anything runs. An operation on
///    the list and on one model ([`Custom::index_and_show`](super::Custom::index_and_show)),
///    run on one model, asks `can_run` about that model and gets the query narrowed to it.
/// 5. The input, then `handle`. An action runs in a database transaction, so an error undoes its
///    writes.
pub(crate) async fn perform<R: Repository>(
    request: &Request,
    kind: Kind,
    key: Option<&str>,
    uri_key: Option<&str>,
    params: &Params,
    input: Input,
) -> laravel::Result<Reply> {
    authorize::repository::<R>(request).await?;
    let definition = definition::<R>();
    let model = match key {
        Some(key) => Some(ops::find::<R>(request, key, Action::Show).await?),
        None => None,
    };
    let custom = find(kind.list(&definition), kind, model.is_some(), uri_key, request).await?;

    let work = async {
        match (&custom.run, model) {
            (Run::Model(run), Some(model)) => {
                allowed(custom, kind, request, Some(&model)).await?;
                run(request, model, input).await
            }
            (Run::Query(run), Some(model)) if custom.place == Place::IndexAndShow => {
                allowed(custom, kind, request, Some(&model)).await?;
                let key = <R::Model as Model>::META.key;
                let query = ops::base_query::<R>(request, Action::Index).await?;
                let one = crate::model::read(&key, &model).clone();
                run(request, query.filter(key.eq(one)), input).await
            }
            (Run::Query(run), _) if kind == Kind::Action && custom.place.selects() => {
                let ids = repositories(request)?;
                let query = selected::<R>(request, params, ids).await?;
                // A page at a time, so `"all"` on a large table doesn't load it into memory.
                let mut pages = query.chunk(CHUNK);
                while let Some(models) = pages.try_next().await? {
                    for model in &models {
                        allowed(custom, kind, request, Some(model)).await?;
                    }
                }
                run(request, query, input).await
            }
            (Run::Query(run), _) => {
                allowed(custom, kind, request, None).await?;
                run(request, ops::base_query::<R>(request, Action::Index).await?, input).await
            }
            // A show operation is only found for a request on one model.
            (Run::Model(_), None) => Err(missing(kind)),
        }
    };

    match kind {
        Kind::Action => db::transaction(async |_| work.await).await,
        Kind::Getter => work.await,
    }
}

/// Finds the operation with the key among those listed for the request, as PHP's
/// `ActionRequest::action` and `GetterRequest::getter` do.
async fn find<'a, M>(
    list: &'a [Custom<M>],
    kind: Kind,
    show: bool,
    uri_key: Option<&str>,
    request: &Request,
) -> laravel::Result<&'a Custom<M>> {
    let Some(custom) = list
        .iter()
        .find(|custom| custom.place.shown(show) && Some(custom.uri_key.as_str()) == uri_key)
    else {
        return Err(missing(kind));
    };

    if (custom.can_see)(request).await? {
        Ok(custom)
    } else {
        Err(error::custom_hidden(kind.word()))
    }
}

/// The `404` of a key no listed operation has.
fn missing(kind: Kind) -> laravel::Error {
    error::custom_not_found(kind.word())
}

/// Asks the operation's `can_run`, and answers PHP's `403` when it refuses.
async fn allowed<M>(custom: &Custom<M>, kind: Kind, request: &Request, model: Option<&M>) -> laravel::Result<()> {
    if (custom.can_run)(request, model).await? {
        Ok(())
    } else {
        Err(error::custom_refused(kind.word()))
    }
}

/// Reads `repositories` from the request's input: `None` for `"all"`, or the ids it lists. Like
/// Laravel's `required` rule, a missing, `null`, empty or `[]` value answers `422`.
fn repositories(request: &Request) -> laravel::Result<Option<Vec<Value>>> {
    match request.parse::<Selection>()?.repositories {
        None | Some(Value::Null) => Err(error::required("repositories")),
        Some(Value::String(text)) if text.is_empty() => Err(error::required("repositories")),
        Some(Value::Array(ids)) if ids.is_empty() => Err(error::required("repositories")),
        Some(Value::String(text)) if text == "all" => Ok(None),
        Some(Value::Array(ids)) => Ok(Some(ids)),
        Some(id) => Ok(Some(vec![id])),
    }
}

/// Returns the query an action on the list runs on, as PHP's `ActionRequest::builder` builds it:
/// the repository's query with the request's search, filters and sort, narrowed to `ids`, newest
/// key first.
async fn selected<R: Repository>(
    request: &Request,
    params: &Params,
    ids: Option<Vec<Value>>,
) -> laravel::Result<Builder<R::Model>> {
    let definition = definition::<R>();
    let query = ops::base_query::<R>(request, Action::Index).await?;
    let query = query::plan(&definition, params, request, query).await?.query;
    let key = <R::Model as Model>::META.key;
    let query = query.latest(key);

    Ok(match ids {
        None => query,
        // An id that can't be a key matches no row, as it matches none in PHP.
        Some(ids) => query.filter(key.is_in(ids.iter().filter_map(key_of_id::<R::Model>).collect::<Vec<_>>())),
    })
}
