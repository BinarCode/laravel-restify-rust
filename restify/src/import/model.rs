//! A model's struct, its relationships and the join rows of its many-to-many relationships.

use std::fmt::Write as _;

use laravel::str::Str;

use crate::import::Generator;
use crate::import::code::{Uses, doc};
use crate::import::columns::{self, ColumnType};
use crate::import::manifest::{Model, Relation};
use crate::import::names::{class, code, field, ident, literal, module};
use crate::import::tasks::Kind;

/// A join row: the struct of a pivot table's own columns, such as `position` on `post_tag`.
#[derive(Debug)]
pub(crate) struct JoinRow {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
    pub timestamps: bool,
    /// The module of the model whose file declares it.
    pub module: String,
}

/// The join rows of every many-to-many relationship with pivot columns, one per table and set of
/// columns, named after the table: `post_tag` gives `PostTag`.
pub(crate) fn join_rows(models: &[&Model]) -> Vec<JoinRow> {
    let mut rows: Vec<JoinRow> = Vec::new();

    for model in models {
        for relation in &model.relations {
            let Some(pivot) = relation
                .pivot
                .as_ref()
                .filter(|pivot| !pivot.columns.is_empty() || pivot.timestamps)
            else {
                continue;
            };
            let same = |row: &JoinRow| {
                row.table == pivot.table && row.columns == pivot.columns && row.timestamps == pivot.timestamps
            };
            if rows.iter().any(same) {
                continue;
            }
            let mut name = ident(&pivot.table.studly());
            if rows.iter().any(|row| row.name == name) {
                name = format!("{name}{}", class(&model.class));
            }
            rows.push(JoinRow {
                name,
                table: pivot.table.clone(),
                columns: pivot.columns.clone(),
                timestamps: pivot.timestamps,
                module: module(&model.class),
            });
        }
    }

    rows
}

/// A `#[morph]` enum: the models a polymorphic relationship can point at, such as the teams and
/// posts a note is written on.
#[derive(Debug)]
pub(crate) struct Morph {
    /// The enum, named after the relationship: `notable` gives `Notable`.
    pub name: String,
    /// The relationship's name in PHP, such as `notable` or `taggable`.
    pub relation: String,
    /// The column of the parent's type, such as `notable_type`.
    pub type_column: String,
    /// The PHP classes of the parents.
    pub parents: Vec<String>,
    /// The module whose file declares the enum.
    pub module: String,
    /// For a morph-to-many relationship, its join row: the struct's name, the table and the pivot
    /// columns. `None` for a morph-to relationship, which the child model declares itself.
    pub join_row: Option<(String, String, Vec<String>)>,
}

/// The morph enums of the application's polymorphic relationships. A morph-to relationship gets
/// one when an application model points back at it with a morph-many or morph-one relationship,
/// and a morph-to-many relationship gets one, with its join row, for each join table.
pub(crate) fn morphs(models: &[&Model], manifest: &crate::import::manifest::Manifest) -> Vec<Morph> {
    let mut morphs: Vec<Morph> = Vec::new();

    for model in models {
        for relation in &model.relations {
            let Some(type_column) = relation.key("morph_type") else {
                continue;
            };
            match relation.kind.as_str() {
                "MorphTo" => {
                    let parents: Vec<String> = models
                        .iter()
                        .filter(|parent| {
                            parent.relations.iter().any(|other| {
                                matches!(other.kind.as_str(), "MorphMany" | "MorphOne")
                                    && other.related == model.class
                                    && other.key("morph_type") == Some(type_column)
                            })
                        })
                        .map(|parent| parent.class.clone())
                        .collect();
                    if !parents.is_empty() {
                        morphs.push(Morph {
                            name: ident(&relation.name.studly()),
                            relation: relation.name.clone(),
                            type_column: type_column.to_owned(),
                            parents,
                            module: module(&model.class),
                            join_row: None,
                        });
                    }
                }
                "MorphToMany" if !is_inverse(relation) => {
                    let Some(pivot) = &relation.pivot else { continue };
                    let related_is_app = manifest
                        .model(&relation.related)
                        .is_some_and(|related| related.is_app_model());
                    if !related_is_app {
                        continue;
                    }
                    if let Some(morph) = morphs.iter_mut().find(|morph| {
                        morph
                            .join_row
                            .as_ref()
                            .is_some_and(|(_, table, _)| *table == pivot.table)
                            && morph.type_column == type_column
                    }) {
                        if !morph.parents.contains(&model.class) {
                            morph.parents.push(model.class.clone());
                        }
                        continue;
                    }
                    let relation_name = type_column.strip_suffix("_type").unwrap_or(type_column).to_owned();
                    morphs.push(Morph {
                        name: ident(&relation_name.studly()),
                        relation: relation_name,
                        type_column: type_column.to_owned(),
                        parents: vec![model.class.clone()],
                        module: module(&model.class),
                        join_row: Some((ident(&pivot.table.studly()), pivot.table.clone(), pivot.columns.clone())),
                    });
                }
                _ => {}
            }
        }
    }

    morphs
}

/// Whether a morph-to-many relationship is the inverse side, PHP's `morphedByMany`.
pub(crate) fn is_inverse(relation: &Relation) -> bool {
    relation.keys.get("inverse").and_then(serde_json::Value::as_bool) == Some(true)
}

impl Generator<'_> {
    /// `UserFactory`, for the user model: `laravel new`'s seeder calls `User::factory()`, so the
    /// application compiles only with it. It fills the columns the starter factory fills, and a task
    /// lists any other column the table requires.
    pub(crate) fn user_factory(&mut self, model: &Model, uses: &mut Uses) -> String {
        if self.manifest.user_model().is_none_or(|user| user.class != model.class) {
            return String::new();
        }
        let filled = [
            ("name", "fake.name()"),
            ("email", "fake.unique().email()"),
            ("email_verified_at", "laravel::now()"),
            ("password", "\"password\""),
        ];
        let mut lines = String::new();
        for (column, value) in filled {
            if model.column(column).is_some() {
                let _ = writeln!(lines, "            {column}: {value},");
            }
        }
        // A column the database needs a value for: not null, without a default, and not one the
        // framework fills itself.
        let required: Vec<String> = model
            .columns
            .iter()
            .filter(|column| !column.nullable && column.default.is_none() && !column.auto_increment)
            .filter(|column| !filled.iter().any(|(name, _)| *name == column.name))
            .filter(|column| !matches!(column.name.as_str(), "created_at" | "updated_at" | "remember_token"))
            .map(|column| code(&column.name))
            .collect();
        let mut marker = String::new();
        if !required.is_empty() {
            let file = self.model_file(model);
            let task = self
                .tasks
                .add(
                    Kind::Setup,
                    "Fill every required column in `UserFactory`",
                    format!(
                        "The seeder `laravel new` wrote creates users with `User::factory()`. The `users` table also \
                         requires {}: give each a value in `UserFactory::definition`, or the seeder fails.",
                        required.join(", ")
                    ),
                )
                .rust(&file, "UserFactory::definition")
                .guide("the framework's `factories.md`");
            let todo = task.marker(8);
            marker = todo;
        }

        uses.add("laravel::model::Faker");
        uses.add("laravel::model::IntoCreate");
        uses.add("laravel::model::create");
        uses.add("laravel::model::factory");
        let name = class(&model.class);
        format!(
            "\n/// Makes users for tests and seeders, as `laravel new`'s `UserFactory` does.\n#[factory({name})]\n\
             pub struct {name}Factory;\n\nimpl {name}Factory {{\n    fn definition(fake: &mut Faker) -> impl \
             IntoCreate<{name}> {{\n{marker}        create!({name} {{\n{lines}        }})\n    }}\n}}\n"
        )
    }

    /// The struct of a model, with its join rows.
    pub(crate) fn model(&mut self, model: &Model, uses: &mut Uses) -> String {
        let name = class(&model.class);
        let mut out = String::new();
        let mut attributes = Vec::new();

        let user = self.manifest.user_model().is_some_and(|user| user.class == model.class);
        let mut options = Vec::new();
        if name.snake().plural() != model.table {
            options.push(format!("table = {}", literal(&model.table)));
        }
        // The framework stores a model's snake-case name in a morph type column; PHP stores its
        // morph map alias, or its class without one.
        let morph = self.morph_name(&model.class);
        if self.morphs.iter().any(|m| m.parents.contains(&model.class)) && morph != name.snake() {
            options.push(format!("morph = {}", literal(&morph)));
        }
        uses.add("laravel::model::model");
        attributes.push(if options.is_empty() {
            "#[model]".to_owned()
        } else {
            format!("#[model({})]", options.join(", "))
        });
        if user {
            uses.add("laravel::auth::Authenticatable");
            attributes.push("#[derive(Authenticatable)]".to_owned());
        }

        out.push_str(&doc(
            0,
            &format!(
                "The PHP model {}{}, on the table {}.",
                code(&model.class),
                model
                    .file
                    .as_deref()
                    .map(|file| format!(" ({})", code(file)))
                    .unwrap_or_default(),
                code(&model.table)
            ),
        ));
        for attribute in attributes {
            let _ = writeln!(out, "{attribute}");
        }
        let _ = writeln!(out, "pub struct {name} {{");

        for column in &model.columns {
            let ty = columns::of(model, column, &self.manifest.app.database);
            out.push_str(&self.column_type_task(model, &column.name, &ty));
            if let Some(import) = ty.base.import() {
                uses.add(import);
            }

            let rust = field(&column.name);
            if rust != column.name {
                let _ = writeln!(out, "    #[column({})]", literal(&column.name));
            }
            if column.name == model.key.name && column.name != "id" {
                out.push_str("    #[key]\n");
            }
            if column.default.is_some() && !column.nullable && !column.auto_increment {
                out.push_str("    #[default]\n");
            }
            // The type column of a polymorphic relationship holds one of its morph enum's names.
            if let Some(morph) = self.morph_to(model, &column.name) {
                uses.add("laravel::model::MorphType");
                let ty = format!("MorphType<{}>", morph.name);
                let ty = if column.nullable { format!("Option<{ty}>") } else { ty };
                let _ = writeln!(out, "    pub {rust}: {ty},");
                continue;
            }
            if ty.never_serialized() || model.hidden.contains(&column.name) {
                out.push_str("    #[serde(skip)]\n");
            } else if let Some(serializer) = ty.php_serializer() {
                self.php_serializer(&ty);
                uses.add("crate::models::php");
                let _ = writeln!(out, "    #[serde(serialize_with = {})]", literal(&serializer));
            }
            let _ = writeln!(out, "    pub {rust}: {},", ty.rust());
        }

        for appended in &model.appends {
            let file = self.model_file(model);
            let task = self
                .tasks
                .add(
                    crate::import::tasks::Kind::Value,
                    format!("The appended attribute {} of `{name}`", code(appended)),
                    format!(
                        "PHP adds {} to the model's JSON (`$appends`), so a relationship that shows a \
                         `{name}` shows it too. The generated model doesn't. When a cassette misses it, serialize the \
                         model by hand, or show the relationship through its repository with `Related::through`.",
                        code(appended)
                    ),
                )
                .php(
                    model
                        .method(&format!("get{}Attribute", appended.studly()))
                        .and_then(|m| m.source.as_deref()),
                )
                .rust(&file, name.clone())
                .guide("`relationships.md`");
            let todo = task.marker(4);
            out.push_str(&todo);
        }

        let relations: Vec<String> = model
            .relations
            .iter()
            .filter_map(|relation| self.relation(model, relation, uses))
            .collect();
        if !relations.is_empty() {
            out.push('\n');
            for relation in relations {
                out.push_str(&relation);
            }
        }
        out.push_str("}\n");

        // `join_row` adds tasks, so it borrows the generator mutably while the rows are read.
        let join_rows = std::mem::take(&mut self.join_rows);
        let rows: Vec<String> = join_rows
            .iter()
            .filter(|row| row.module == module(&model.class))
            .map(|row| self.join_row(model, row, uses))
            .collect();
        self.join_rows = join_rows;
        for row in rows {
            out.push('\n');
            out.push_str(&row);
        }
        let morphs = std::mem::take(&mut self.morphs);
        for morph in morphs.iter().filter(|morph| morph.module == module(&model.class)) {
            out.push('\n');
            out.push_str(&self.morph_enum(model, morph, uses));
        }
        self.morphs = morphs;

        out
    }

    /// The name PHP stores for a model in a morph type column: its morph map alias, or its class.
    pub(crate) fn morph_name(&self, class: &str) -> String {
        let manifest = self.manifest;
        let alias = manifest.app.morph_map.iter().find(|(_, mapped)| *mapped == class);
        alias.map_or_else(|| class.to_owned(), |(alias, _)| alias.clone())
    }

    /// The morph-to relationship of a model whose type column is `column`.
    pub(crate) fn morph_to(&self, model: &Model, column: &str) -> Option<&crate::import::model::Morph> {
        self.morphs.iter().find(|morph| {
            morph.join_row.is_none() && morph.module == module(&model.class) && morph.type_column == column
        })
    }

    /// A morph enum, with the join row of a morph-to-many relationship, and a task to check that
    /// the database holds no other type.
    fn morph_enum(&mut self, model: &Model, morph: &crate::import::model::Morph, uses: &mut Uses) -> String {
        uses.add("laravel::model::morph");
        let mut out = doc(
            0,
            &format!("The models a {} relationship can point at.", code(&morph.relation)),
        );
        let _ = writeln!(out, "#[morph]\npub enum {} {{", morph.name);
        for parent in &morph.parents {
            let parent_name = class(parent);
            if *parent != model.class {
                uses.add(&format!("crate::models::{parent_name}"));
            }
            let _ = writeln!(out, "    {parent_name}({parent_name}),");
        }
        out.push_str("}\n");

        let table = morph
            .join_row
            .as_ref()
            .map_or(model.table.as_str(), |(_, table, _)| table.as_str());
        let names: Vec<String> = morph
            .parents
            .iter()
            .map(|parent| code(&self.morph_name(parent)))
            .collect();
        let file = self.model_file(model);
        let task = self
            .tasks
            .add(
                crate::import::tasks::Kind::Type,
                format!("Check the types `{}` can point at", morph.name),
                format!(
                    "Rust reads {} only when it holds one of {}: the models with a relationship back to it. Run {} \
                     on the PHP database. Add a variant for each other type, or a row of that type fails to load.",
                    code(&format!("{table}.{}", morph.type_column)),
                    names.join(", "),
                    code(&format!("SELECT DISTINCT {} FROM {table}", morph.type_column))
                ),
            )
            .rust(&file, morph.name.clone())
            .guide("the framework's `model-relationships.md`, \"Declaring polymorphic relationships\"");
        // The marker goes above the variants, where a missing type is added.
        let header = format!("pub enum {} {{\n", morph.name);
        let mut out = out.replacen(&header, &format!("{header}{}", task.marker(4)), 1);

        if let Some((row, table, columns)) = &morph.join_row {
            uses.add("laravel::model::join_row");
            uses.add("laravel::model::MorphKey");
            let _ = write!(
                out,
                "\n{}#[join_row(table = {})]\npub struct {row} {{\n    pub {}: MorphKey<{}>,\n",
                doc(0, &format!("A row of the pivot table {}.", code(table))),
                literal(table),
                field(&morph.relation),
                morph.name
            );
            out.push_str(&self.join_row_fields(model, row, table, columns, uses));
            out.push_str("}\n");
        }

        out
    }

    /// A task for a column whose type may not give PHP's JSON, and its marker, at 4 spaces, for
    /// the line above the column.
    fn column_type_task(&mut self, model: &Model, column: &str, ty: &ColumnType) -> String {
        let Some(doubt) = &ty.doubt else {
            return String::new();
        };
        let file = self.model_file(model);
        let item = format!("{}::{}", class(&model.class), field(column));
        let task = self
            .tasks
            .add(
                crate::import::tasks::Kind::Type,
                format!("Check the type of `{item}`"),
                doubt,
            )
            .rust(&file, item)
            .guide("`fields.md`, \"How each type is written\"");

        task.marker(4)
    }

    /// Records that the `php` module needs the serializer of this type.
    fn php_serializer(&mut self, ty: &ColumnType) {
        if let Some(count) = ty.decimals {
            self.decimals.insert(count);
        }
    }

    /// One relationship field, or `None` for a kind Restify can't load or a model outside the
    /// application.
    fn relation(&self, model: &Model, relation: &Relation, uses: &mut Uses) -> Option<String> {
        let related = self
            .manifest
            .model(&relation.related)
            .filter(|related| related.is_app_model())?;
        let related_name = class(&related.class);
        if related.class != model.class {
            uses.add(&format!("crate::models::{related_name}"));
        }
        let own = module(&model.class);
        let mut options = Vec::new();

        let (attribute, ty) = match relation.kind.as_str() {
            "BelongsTo" => {
                let foreign = relation.key("foreign_key").unwrap_or_default();
                if foreign != format!("{}_id", relation.name) {
                    options.push(format!("foreign_key = {}", literal(foreign)));
                }
                if let Some(owner) = relation.key("owner_key").filter(|owner| *owner != related.key.name) {
                    options.push(format!("owner_key = {}", literal(owner)));
                }
                let optional = model.column(foreign).is_none_or(|column| column.nullable);
                uses.add("laravel::model::BelongsTo");
                let ty = if optional {
                    format!("BelongsTo<Option<{related_name}>>")
                } else {
                    format!("BelongsTo<{related_name}>")
                };
                ("belongs_to", ty)
            }
            "HasMany" | "HasOne" => {
                let foreign = relation.key("foreign_key").unwrap_or_default();
                if foreign != format!("{own}_id") {
                    options.push(format!("foreign_key = {}", literal(foreign)));
                }
                if let Some(local) = relation.key("local_key").filter(|local| *local != model.key.name) {
                    options.push(format!("local_key = {}", literal(local)));
                }
                // Eloquent leaves soft-deleted rows out of every relationship.
                if let Some(soft) = &related.soft_deletes {
                    options.push(format!("filter = {related_name}::{}.is_null()", field(&soft.column)));
                }
                if relation.kind == "HasMany" {
                    uses.add("laravel::model::HasMany");
                    ("has_many", format!("HasMany<{related_name}>"))
                } else {
                    uses.add("laravel::model::HasOne");
                    ("has_one", format!("HasOne<Option<{related_name}>>"))
                }
            }
            "BelongsToMany" => {
                let pivot = relation.pivot.as_ref()?;
                let other = module(&related.class);
                let row = self.join_rows.iter().find(|row| {
                    row.table == pivot.table && row.columns == pivot.columns && row.timestamps == pivot.timestamps
                });
                let mut tables = [own.clone(), other.clone()];
                tables.sort();
                if row.is_none() && pivot.table != tables.join("_") {
                    options.push(format!("table = {}", literal(&pivot.table)));
                }
                if relation
                    .key("foreign_pivot_key")
                    .is_some_and(|key| key != format!("{own}_id"))
                {
                    options.push(format!(
                        "foreign_join_key = {}",
                        literal(relation.key("foreign_pivot_key").unwrap_or_default())
                    ));
                }
                if relation
                    .key("related_pivot_key")
                    .is_some_and(|key| key != format!("{other}_id"))
                {
                    options.push(format!(
                        "related_join_key = {}",
                        literal(relation.key("related_pivot_key").unwrap_or_default())
                    ));
                }
                uses.add("laravel::model::BelongsToMany");
                let ty = match row {
                    Some(row) => {
                        if row.module != own {
                            uses.add(&format!("crate::models::{}", row.name));
                        }
                        format!("BelongsToMany<{related_name}, {}>", row.name)
                    }
                    None => format!("BelongsToMany<{related_name}>"),
                };
                ("belongs_to_many", ty)
            }
            "MorphTo" => {
                let morph = self.morph_to(model, relation.key("morph_type")?)?;
                let nullable = relation
                    .key("foreign_key")
                    .and_then(|column| model.column(column))
                    .is_some_and(|column| column.nullable);
                uses.add("laravel::model::MorphTo");
                let ty = if nullable {
                    format!("MorphTo<Option<{}>>", morph.name)
                } else {
                    format!("MorphTo<{}>", morph.name)
                };
                ("morph_to", ty)
            }
            "MorphMany" | "MorphOne" => {
                // The child declares the keys on its `#[morph_to]`, which the enum exists for.
                let morph = self.morphs.iter().find(|morph| {
                    morph.join_row.is_none()
                        && morph.module == module(&related.class)
                        && Some(morph.type_column.as_str()) == relation.key("morph_type")
                })?;
                options.push(format!("{related_name}::{}", field(&morph.relation)));
                if let Some(local) = relation.key("local_key").filter(|local| *local != model.key.name) {
                    options.push(format!("local_key = {}", literal(local)));
                }
                if let Some(soft) = &related.soft_deletes {
                    options.push(format!("filter = {related_name}::{}.is_null()", field(&soft.column)));
                }
                if relation.kind == "MorphMany" {
                    uses.add("laravel::model::MorphMany");
                    ("morph_many", format!("MorphMany<{related_name}>"))
                } else {
                    uses.add("laravel::model::MorphOne");
                    ("morph_one", format!("MorphOne<Option<{related_name}>>"))
                }
            }
            "MorphToMany" if !is_inverse(relation) => {
                let pivot = relation.pivot.as_ref()?;
                let morph = self.morphs.iter().find(|morph| {
                    morph
                        .join_row
                        .as_ref()
                        .is_some_and(|(_, table, _)| *table == pivot.table)
                        && Some(morph.type_column.as_str()) == relation.key("morph_type")
                })?;
                let (row, _, columns) = morph.join_row.as_ref()?;
                if morph.module != own {
                    uses.add(&format!("crate::models::{row}"));
                }
                options.push(format!("{row}::{}", field(&morph.relation)));
                if relation
                    .key("related_pivot_key")
                    .is_some_and(|key| key != format!("{}_id", module(&related.class)))
                {
                    options.push(format!(
                        "related_join_key = {}",
                        literal(relation.key("related_pivot_key").unwrap_or_default())
                    ));
                }
                uses.add("laravel::model::MorphToMany");
                let ty = if columns.is_empty() {
                    format!("MorphToMany<{related_name}>")
                } else {
                    format!("MorphToMany<{related_name}, {row}>")
                };
                ("morph_to_many", ty)
            }
            _ => return None,
        };

        let attribute = if options.is_empty() {
            format!("#[{attribute}]")
        } else {
            format!("#[{attribute}({})]", options.join(", "))
        };

        Some(format!("    {attribute}\n    pub {}: {ty},\n", field(&relation.name)))
    }

    /// A join row's struct.
    fn join_row(&mut self, model: &Model, row: &JoinRow, uses: &mut Uses) -> String {
        uses.add("laravel::model::join_row");
        let mut names = row.columns.clone();
        // PHP's `withTimestamps()` lists the two columns among the pivot's columns too.
        if row.timestamps {
            for timestamp in ["created_at", "updated_at"] {
                if !names.iter().any(|name| name == timestamp) {
                    names.push(timestamp.to_owned());
                }
            }
        }

        let mut out = doc(0, &format!("A row of the pivot table {}.", code(&row.table)));
        let _ = writeln!(out, "#[join_row(table = {})]", literal(&row.table));
        let _ = writeln!(out, "pub struct {} {{", row.name);
        out.push_str(&self.join_row_fields(model, &row.name, &row.table, &names, uses));
        out.push_str("}\n");
        out
    }

    /// The fields of a join row for the pivot columns `names` of `table`, typed from the
    /// manifest's description of the table.
    fn join_row_fields(&mut self, model: &Model, row: &str, table: &str, names: &[String], uses: &mut Uses) -> String {
        let pivot = model
            .relations
            .iter()
            .filter_map(|relation| relation.pivot.as_ref())
            .find(|pivot| pivot.table == table);
        let mut out = String::new();
        for name in names {
            let column = pivot.and_then(|pivot| pivot.table_columns.iter().find(|column| &column.name == name));
            let ty = match column {
                Some(column) => columns::of_pivot(column, &self.manifest.app.database),
                None => {
                    let file = self.model_file(model);
                    let item = format!("{row}::{}", field(name));
                    let task = self
                        .tasks
                        .add(
                            crate::import::tasks::Kind::Type,
                            format!("Check the type of `{item}`"),
                            format!(
                                "The manifest doesn't describe the columns of {}, so {} is read as a `String`. Export \
                                 again with a newer `restify:export`, or set its type by hand.",
                                code(table),
                                code(name)
                            ),
                        )
                        .rust(&file, item)
                        .guide("the framework's `model-relationships.md`, \"Defining join-row models\"");
                    out.push_str(&task.marker(4));
                    ColumnType {
                        base: columns::Base::Text,
                        nullable: false,
                        integer_boolean: false,
                        decimals: None,
                        date_cast: false,
                        doubt: None,
                    }
                }
            };
            if let Some(import) = ty.base.import() {
                uses.add(import);
            }
            if column.is_some_and(|column| column.default.is_some() && !column.nullable) {
                out.push_str("    #[default]\n");
            }
            if let Some(serializer) = ty.php_serializer() {
                self.php_serializer(&ty);
                uses.add("crate::models::php");
                let _ = writeln!(out, "    #[serde(serialize_with = {})]", literal(&serializer));
            }
            let _ = writeln!(out, "    pub {}: {},", field(name), ty.rust());
        }
        out
    }
}
