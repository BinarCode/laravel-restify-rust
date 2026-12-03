# Export for Restify for Rust

`php artisan restify:export` describes your running Restify application in one file, `restify-manifest.json`. Restify for Rust reads that file with `restify:import` and generates a Rust application that serves the same HTTP API.

The command runs inside your booted application. That is how it sees values that only exist at runtime: the resolved config, the field lists your repositories build, the morph map, the routes and the database columns.

## Run it

```bash
php artisan restify:export
```

It writes `restify-manifest.json` to the application's base path and prints what it could not read.

| Option | Default | What it does |
| --- | --- | --- |
| `--output=path` | `restify-manifest.json` in the base path | Where to write the file. |
| `--pretty` | off | Indent the JSON so it is easier to read and diff. |
| `--root=path` | the base path | The folder that paths in the manifest are relative to. |

Commit the manifest next to your code if you want to see, in a diff, how your API changes between two exports. Two exports of the same code give the same bytes.

## What it never does

- **It never runs your closures.** A `canSee(fn ..)`, `value(fn ..)` or `hideFromIndex(fn ..)` is reported as "a closure is set here", with its source code quoted. Your `fields()`, `related()`, `actions()`, `getters()` and `rules()` methods do run, because the field and action objects only exist once they are built.
- **It never exports a secret.** From the environment it reads only `config('restify')`, `hashing.driver` and two Sanctum settings. In `config('restify')`, a value whose key ends in `token`, `secret`, `password` or `key` is replaced by `[redacted]`.
- **It never writes an absolute path.** Paths are relative to the base path. Vendor and framework code is not quoted at all.

## When something cannot be read

The field lists are built with a request that has **no logged-in user** and **no route**. If your `fields()` method needs one while it builds the list (for example `field('owner')->value($request->user()->id)`, where `->value(..)` gets the user's id directly instead of a closure), that list cannot be built.

The export does not stop. It sets that part to `null` and adds an entry to `issues`:

```json
{
  "repository": "App\\Restify\\PostRepository",
  "part": "views.store",
  "exception": "Error",
  "message": "Call to a member function id() on null"
}
```

To fix it, move the request-dependent part into a closure: `->value(fn ($request) => $request->user()->id)`. The export then quotes the closure instead of failing on it.

## The file

The shape is checked by a JSON Schema, [`oracle/manifest.schema.json`](../../oracle/manifest.schema.json), which also lists the type and nullability of every key. Every key is always present; a value that is unknown is `null`.

```json
{
  "version": 1,
  "app": { ... },
  "models": [ ... ],
  "repositories": [ ... ],
  "issues": [ ... ],
  "sources": { ... }
}
```

| Key | What it holds |
| --- | --- |
| `version` | The version of this shape, `1`. It changes when a key changes meaning or is removed, not when one is added. |
| `app` | Application-wide settings and the route list. |
| `models` | Every Eloquent model involved, sorted by class. |
| `repositories` | Every registered repository, sorted by `uri_key`. |
| `issues` | What could not be read, in the order it happened. |
| `sources` | The quoted code of your closures and methods, keyed by span id. |

### Three small types used everywhere

**Span id.** A string `path:start-end`, such as `app/Restify/PostRepository.php:75-75`. It is a key of `sources`. A span is always whole lines, because PHP only reports which lines a closure is on, not the columns.

```json
"app/Restify/PostRepository.php:75-75": {
  "file": "app/Restify/PostRepository.php",
  "start": 75,
  "end": 75,
  "code": "                ->canSee(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin())\n"
}
```

**Option.** A setting that can be a plain value, a closure or an object. It is one of:

| Form | Meaning |
| --- | --- |
| `{"kind": "value", "value": ...}` | A plain value, such as a default of `0`. |
| `{"kind": "closure", "source": "<span id>", "negate": false}` | A closure. `source` is `null` for closures in vendor code. `negate: true` means the setting is the opposite of what the closure returns: `hideFromIndex(fn)` is stored by Restify as "shown on index when `fn` returns false". |
| `{"kind": "object", "class": "..."}` | An object, such as an invokable class or a filter. |

**Toggle.** An on/off setting: `true`, `false`, or the closure or object Option that decides it for each request.

### `app`

| Key | What it holds |
| --- | --- |
| `versions` | `php` (major.minor), `laravel` and `restify` (`null` if Composer does not know it). |
| `database` | The default `connection` name and its `driver` (`sqlite`, `mysql`, `pgsql`, ...). How booleans, decimals and dates look in JSON depends on the driver. |
| `config` | The resolved `config('restify')`, with keys sorted and secrets redacted. |
| `hashing` | `driver`: the password hashing driver, such as `bcrypt`. |
| `sanctum` | `expiration` (minutes, or `null` for never), `token_prefix`, and `stateful`: whether the `api` group logs single-page apps in with the session cookie (Sanctum's `statefulApi()`). `null` when Laravel Sanctum is not installed. |
| `morph_map` | `Relation::morphMap()`: the name stored in `*_type` columns, mapped to the model class. |
| `routes` | Every route under `restify.base`, plus Restify's own routes elsewhere, such as those of `Route::restifyAuth()`. Each has `uri`, `methods` (without `HEAD`), `name`, `action` and `middleware` as declared (`api`, `auth:sanctum`, ...). Sorted by `uri`. |
| `repository_order` | The repository classes in the order Restify registered them. `repositories` is sorted by URI key, but the MCP server lists repositories in this order. |
| `view_restify` | The `viewRestify` gate, which `AuthorizeRestify` asks on every request outside `local`. `defined` says whether the gate exists. `source` is the gate's closure when you wrote it, and `null` for the package's default gate, which lets nobody in. `check` is the callback you gave `Restify::auth()`, if any. |
| `mcp_servers` | The MCP servers. `web` lists those of `Mcp::web()`, sorted by `uri`, each with its `server` class and its `middleware`. `local` lists the handles of `Mcp::local()` servers. Both are empty when Laravel MCP is not installed. |

### `models[]`

| Key | What it holds |
| --- | --- |
| `class`, `file` | The model class and its file (`null` for a model outside your code, such as Sanctum's `PersonalAccessToken`). |
| `connection`, `driver`, `table` | Where the rows live. |
| `traits` | Every trait the model uses, sorted, such as `SoftDeletes` or `HasApiTokens`. |
| `key` | `name`, `type` (`int` or `string`) and `incrementing`. |
| `timestamps` | The `created_at` and `updated_at` column names, or `null` when the model has no timestamps. |
| `date_format` | The model's `$dateFormat`, when it sets one. |
| `soft_deletes` | `{"column": "deleted_at"}` when the model uses `SoftDeletes`, otherwise `null`. |
| `global_scopes` | The names of the model's global scopes, sorted: a scope class's name, or the name a closure scope was added under. It includes the scopes added with `#[ScopedBy]` or by a trait. It leaves out the soft-deletes scope, which `soft_deletes` already says. |
| `casts` | `getCasts()`, keys sorted. |
| `fillable`, `guarded`, `hidden`, `visible`, `appends` | The model's lists, as the model returns them. |
| `accessors` | Attributes that exist only as accessors, sorted. |
| `columns` | `Schema::getColumns()` of the table, in table order: `name`, `type_name`, `type`, `nullable`, `default`, `auto_increment`. |
| `indexes` | `Schema::getIndexes()` of the table, sorted by name: `name`, `columns`, `unique`, `primary`. `restify:import --migrations` creates the same indexes. |
| `relations` | Each relation method, found the way `php artisan model:show` finds them: `name`, `kind` (`BelongsTo`, `HasMany`, `BelongsToMany`, ...), `related` class, `keys` (the columns it joins on), `pivot` (`table`, `columns` from `withPivot`, `timestamps`, `using`, and `table_columns` and `table_indexes`, the pivot table's own columns and indexes in the shape of `columns` and `indexes`) for many-to-many relations, and the `source` of the method. |
| `methods` | Methods you wrote in the model, such as `booted`, with their spans. |

### `repositories[]`

| Key | What it holds |
| --- | --- |
| `class`, `file`, `model` | The repository, its file and its model class. |
| `uri_key` | The URL segment: `/api/restify/{uri_key}`. |
| `traits` | Every trait the repository uses, sorted. `HasMcpTools` means the repository is served over MCP. |
| `type` | The `type` of each resource in responses: the table name unless `$type` is set. `null` if you override `getType()`. |
| `static` | Every public static property, sorted by name: `search`, `match`, `sort`, `related`, `with`, `defaultPerPage`, `public`, `middleware`, and so on. |
| `methods` | Methods you wrote in the repository (`fields`, `related`, `indexQuery`, ...), each with `overrides: true` when it replaces a `Repository` method. |
| `fields` | Each distinct field of the views below, described once. |
| `views` | For each kind of request, the field list Restify's own `collectFields()` returns, as positions in `fields`. The kinds are `index`, `show`, `store`, `update`, `store_bulk`, `update_bulk`, and `mcp_` versions of each. |
| `related` | The entries of `include()` / `related()` / `$related`, in order. Each has `key` (the name used in `?related=`), `kind` (`field` for a relation field such as `BelongsTo::make(..)`, `relation` for a plain relation name, `callback` for a closure), the `relation` method, and the `field` for a relation field. |
| `matches` | What clients may filter by: `matches()` (by default the primary key) followed by matchable fields. Each has `column`, `type` (`integer`, `text`, `bool`, `datetime`, `between`, `array`, ...), `class`, and the `using` and `can_see` closures when set. |
| `sorts` | What clients may sort by: `sorts()` (by default the table-qualified key, such as `posts.id`), then sortable fields, then sortable `BelongsTo` / `HasOne` relation fields. Each has `column`, `origin` and `using`. |
| `searchables` | What `?search=` looks in: `searchables()`, then searchable fields, then searchable `BelongsTo` fields (with their `relation`). |
| `filters` | The advanced filters of `filters()`. Each has `class`, `file`, `key` (the name clients send in `?filters=`), `listing` (what `GET /{uri_key}/filters` shows for it), the `can_see` closure, the span of its `filter` method, and the other methods you wrote. |
| `actions` | Each action: `class`, `uri_key`, `name`, `standalone`, `destructive`, where it shows (`show_on_index`, `show_on_show`), its `rules()`, the `can_see` and `can_run` closures, the span of `handle`, and the other methods you wrote. |
| `getters` | The same for getters, without `standalone` and `destructive`, plus `excluded_middleware`. |
| `policy` | The model's policy: `class`, `file`, and every method you wrote (`allowRestify`, `show`, `store`, `storeBulk`, ...) with its span and its number of `parameters`. A method such as `attachUsers(User $user, Team $team, User $member)` has 3: it also gets the model being attached. `null` when the model has no policy. |

### A field

| Key | What it holds |
| --- | --- |
| `attribute` | The model attribute the field reads and writes. |
| `key` | The name in `attributes` and in request bodies: the label when one is set, otherwise the attribute. |
| `class` | The field class, such as `Binaryk\LaravelRestify\Fields\Field` or `...\BelongsTo`. |
| `computed` | The closure of a field built from a closure alone, such as `field(fn () => ..)`. |
| `relation` | For a relation field: the relation `name` and the `repository` that renders it. |
| `rules` | The rules for `store`, `update`, `store_bulk` and `update_bulk`, as Restify validates them: `rules()` merged with the rules for that kind of write. Rule strings are as you wrote them. A rule object is `{"kind": "object", "class", "string"}`, where `string` is the rule string for Laravel's `Unique`, `Exists`, `In`, `NotIn` and `Dimensions` rules without a query closure, and `null` otherwise. |
| `messages` | Custom validation messages by rule name. |
| `hidden`, `readonly` | Toggles. |
| `show_on_index`, `show_on_show`, `show_on_mcp`, `hide_from_mcp` | Toggles. A field shows on index when it is not `hidden` and `show_on_index` is on; the same goes for show and MCP. |
| `searchable`, `matchable`, `sortable` | `null` when off, otherwise the `column`, the `type` and a `using` Option when a closure or filter replaces the column. |
| `search_columns` | For a `BelongsTo` field: the related columns its `searchable([..])` lists. |
| `default`, `value`, `fill_default`, `description` | Options set by `default(..)`, `value(..)`, `defaultCallback(..)` and `description(..)`. |
| `action` | The class of an action attached with `->action(..)`. |
| `callbacks` | The other closures that are set, by name: `can_see`, `can_store`, `can_update`, `can_patch`, `can_update_bulk`, `resolve_callback`, `index_callback`, `show_callback`, `store_callback`, `store_bulk_callback`, `update_callback`, `fill_callback`, `after_store`, `after_update`, `tool_schema`, and for `BelongsToMany` and `MorphToMany` fields `can_attach`, `can_detach`, `can_sync`, `attach_callback` and `detach_callback`. A name that is missing is not set. |
| `pivots` | For a `BelongsToMany` or `MorphToMany` field: its pivot fields from `withPivot(..)`, each described like a field. `null` for other fields. |

## Example

This example is cut down from the manifest of the package's test blog (`tests/Oracle/manifest.snapshot.json`), with the namespaces shortened to `App\`. The `featured` field is shown to admins only:

```php
field('featured')
    ->rules('boolean')
    ->canSee(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin())
    ->canStore(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin())
    ->canUpdate(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin()),
```

```json
{
  "class": "App\\Restify\\PostRepository",
  "file": "app/Restify/PostRepository.php",
  "uri_key": "posts",
  "type": "posts",
  "model": "App\\Models\\Post",
  "fields": [
    {
      "attribute": "featured",
      "key": "featured",
      "class": "Binaryk\\LaravelRestify\\Fields\\Field",
      "rules": { "store": ["boolean"], "update": ["boolean"], "store_bulk": ["boolean"], "update_bulk": ["boolean"] },
      "hidden": false,
      "readonly": false,
      "show_on_index": true,
      "show_on_show": true,
      "callbacks": {
        "can_see": { "kind": "closure", "source": "app/Restify/PostRepository.php:75-75", "negate": false },
        "can_store": { "kind": "closure", "source": "app/Restify/PostRepository.php:76-76", "negate": false },
        "can_update": { "kind": "closure", "source": "app/Restify/PostRepository.php:77-77", "negate": false }
      }
    }
  ],
  "views": { "index": [0], "show": [0], "store": [0] },
  "related": [{ "key": "tags", "kind": "relation", "relation": "tags", "field": null, "using": null }],
  "matches": [{ "column": "id", "class": "Binaryk\\LaravelRestify\\Filters\\MatchFilter", "can_see": null, "type": "integer", "using": null }],
  "sorts": [{ "column": "id", "origin": "repository", "relation": null, "using": null }],
  "policy": {
    "class": "App\\Policies\\PostPolicy",
    "file": "app/Policies/PostPolicy.php",
    "methods": [{ "name": "allowRestify", "static": false, "overrides": false, "source": "app/Policies/PostPolicy.php:14-17" }]
  }
}
```

The real file has every key of every object; this excerpt leaves most of them out.

## Next step

Give the manifest to `restify:import` in your Rust application. [Migrating from PHP](../../restify/docs/migrating-from-php.md) gives the whole procedure. The `restify-migrate` skill of the `laravel-restify` Rust crate walks an AI coding agent through it: export, record, import, translate the quoted closures, and replay the recorded requests until the Rust application answers the same.
