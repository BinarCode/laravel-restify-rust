//! [`Loaded`]: reading the models a relationship field holds once it is loaded.
//!
//! The framework has no function that goes from a relation method, such as `Post::comments`, to
//! the models it loaded into the field `post.comments`. Each field type has its own public
//! `try_loaded()`, so this trait gives them one shape.

use laravel::model::{
    BelongsTo, BelongsToMany, HasMany, HasManyThrough, HasOne, HasOneThrough, JoinItem, Joined, Model, MorphMany,
    MorphOne, MorphToMany, MorphedByMany,
};
use serde::Serialize;
use serde_json::Value;

/// A relationship field of a model, such as `BelongsTo<User>` or `HasMany<Comment>`.
/// [`Related::through`](crate::Related::through) reads the loaded related models from it.
///
/// Every relationship field type of the framework implements it, except `MorphTo`, which can hold
/// several kinds of model.
#[diagnostic::on_unimplemented(
    message = "`{Self}` isn't a relationship field holding `{N}` models",
    label = "expected the model's field for this relationship, such as `&post.comments`",
    note = "pass a closure that returns the relationship's field, such as `|post| &post.comments`, and check that the repository serves the field's model"
)]
pub trait Loaded<N> {
    /// Whether the field holds at most one model, as `BelongsTo` and `HasOne` do.
    #[doc(hidden)]
    fn __one(&self) -> bool;

    /// Returns the loaded models, or `None` when the relationship isn't loaded.
    #[doc(hidden)]
    fn __models(&self) -> Option<Vec<&N>>;

    /// Returns the join row of each loaded model, as JSON, for a many-to-many field that reads a
    /// join row. `None` for any other field.
    #[doc(hidden)]
    fn __joins(&self) -> Option<Vec<Value>> {
        None
    }
}

macro_rules! one {
    ($($field:ident),*) => { $(
        impl<N: Model> Loaded<N> for $field<N> {
            fn __one(&self) -> bool {
                true
            }

            fn __models(&self) -> Option<Vec<&N>> {
                self.try_loaded().map(|model| vec![model])
            }
        }

        impl<N: Model> Loaded<N> for $field<Option<N>> {
            fn __one(&self) -> bool {
                true
            }

            fn __models(&self) -> Option<Vec<&N>> {
                self.try_loaded().map(|model| model.iter().collect())
            }
        }
    )* };
}

one!(BelongsTo, HasOne, HasOneThrough, MorphOne);

macro_rules! many {
    ($($field:ident),*) => { $(
        impl<N: Model> Loaded<N> for $field<N> {
            fn __one(&self) -> bool {
                false
            }

            fn __models(&self) -> Option<Vec<&N>> {
                self.try_loaded().map(|models| models.iter().collect())
            }
        }
    )* };
}

many!(HasMany, HasManyThrough, MorphMany);

// One impl over every join item: an impl for `()` and another for join rows would overlap.
macro_rules! joined {
    ($($field:ident),*) => { $(
        impl<N: Model, J: JoinItem<N>> Loaded<N> for $field<N, J>
        where
            J::Item: AsModel<N>,
        {
            fn __one(&self) -> bool {
                false
            }

            fn __models(&self) -> Option<Vec<&N>> {
                self.try_loaded().map(|items| items.iter().map(AsModel::model).collect())
            }

            fn __joins(&self) -> Option<Vec<Value>> {
                self.try_loaded()?.iter().map(AsModel::join).collect()
            }
        }
    )* };
}

joined!(BelongsToMany, MorphToMany, MorphedByMany);

/// An item of a many-to-many field: the model alone, or the model with its join row.
#[doc(hidden)]
pub trait AsModel<N> {
    fn model(&self) -> &N;

    /// The join row as JSON, when the item has one.
    fn join(&self) -> Option<Value>;
}

impl<N: Model> AsModel<N> for N {
    fn model(&self) -> &N {
        self
    }

    fn join(&self) -> Option<Value> {
        None
    }
}

impl<N: Model, J: Serialize> AsModel<N> for Joined<N, J> {
    fn model(&self) -> &N {
        &self.model
    }

    fn join(&self) -> Option<Value> {
        serde_json::to_value(&self.join).ok()
    }
}
