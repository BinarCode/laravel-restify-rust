<?php

namespace BinarCode\RestifyRustMigrate\Export;

use Illuminate\Contracts\Auth\MustVerifyEmail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\ModelInspector;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\HasOneOrMany;
use Illuminate\Database\Eloquent\Relations\HasOneOrManyThrough;
use Illuminate\Database\Eloquent\Relations\MorphOneOrMany;
use Illuminate\Database\Eloquent\Relations\MorphTo;
use Illuminate\Database\Eloquent\Relations\MorphToMany;
use Illuminate\Database\Eloquent\Relations\Relation;
use Illuminate\Database\Eloquent\SoftDeletes;
use Illuminate\Database\Eloquent\SoftDeletingScope;
use ReflectionClass;

/**
 * Describes an Eloquent model as the manifest's `Model` object.
 *
 * Relations and accessors are found by Laravel's own `ModelInspector`, the class behind `php artisan model:show`.
 * It calls each relation method once to read the relation; this class then reads the keys from that relation.
 * Columns come from `Schema::getColumns()` of the model's connection.
 */
final class ModelExporter
{
    public function __construct(
        private readonly Sources $sources,
        private readonly ModelInspector $inspector,
    ) {}

    /**
     * @param  class-string<Model>  $class
     * @return array<string, mixed>
     */
    public function describe(string $class): array
    {
        $model = new $class;
        $info = $this->inspect($class);
        $connection = $model->getConnection();

        $relations = [];
        foreach ($info['relations'] as $relation) {
            $relations[$relation['name']] = $this->relation($model, $relation['name']);
        }
        ksort($relations);

        $accessors = $info['accessors'];
        sort($accessors);

        $soft = in_array(SoftDeletes::class, class_uses_recursive($model), true)
            && method_exists($model, 'getDeletedAtColumn');

        return [
            'class' => $class,
            'file' => $this->sources->relative((new ReflectionClass($class))->getFileName()),
            'connection' => $connection->getName(),
            'driver' => $connection->getDriverName(),
            'table' => $model->getTable(),
            'traits' => Sources::traits($class),
            // Restify's register endpoint emails a verification link to a user model that implements it.
            'must_verify_email' => $model instanceof MustVerifyEmail,
            'key' => [
                'name' => $model->getKeyName(),
                'type' => $model->getKeyType(),
                'incrementing' => $model->getIncrementing(),
            ],
            'timestamps' => $model->usesTimestamps() ? [
                'created_at' => $model->getCreatedAtColumn(),
                'updated_at' => $model->getUpdatedAtColumn(),
            ] : null,
            'date_format' => $this->dateFormat($model),
            'soft_deletes' => $soft ? ['column' => $model->getDeletedAtColumn()] : null,
            'global_scopes' => $this->globalScopes($model),
            'casts' => Sources::object((array) $this->sources->value($this->sorted($model->getCasts()))),
            'fillable' => $model->getFillable(),
            'guarded' => $model->getGuarded(),
            'hidden' => $model->getHidden(),
            'visible' => $model->getVisible(),
            'appends' => $model->getAppends(),
            'accessors' => $accessors,
            'columns' => $this->columns($model, $model->getTable()),
            'indexes' => $this->indexes($model, $model->getTable()),
            'relations' => array_values($relations),
            'methods' => $this->sources->appMethods($class, Model::class),
        ];
    }

    /**
     * `Schema::getColumns()` of a table on the model's connection, in table order.
     *
     * @return list<array<string, mixed>>
     */
    private function columns(Model $model, string $table): array
    {
        return array_map(fn (array $column): array => [
            'name' => $column['name'],
            'type_name' => $column['type_name'],
            'type' => $column['type'],
            'nullable' => $column['nullable'],
            'default' => $column['default'],
            'auto_increment' => $column['auto_increment'],
        ], $model->getConnection()->getSchemaBuilder()->getColumns($table));
    }

    /**
     * `Schema::getIndexes()` of a table on the model's connection, sorted by name.
     *
     * @return list<array<string, mixed>>
     */
    private function indexes(Model $model, string $table): array
    {
        $indexes = array_map(fn (array $index): array => [
            'name' => $index['name'],
            'columns' => $index['columns'],
            'unique' => $index['unique'],
            'primary' => $index['primary'],
        ], $model->getConnection()->getSchemaBuilder()->getIndexes($table));

        usort($indexes, fn (array $a, array $b): int => strcmp((string) $a['name'], (string) $b['name']));

        return $indexes;
    }

    /**
     * The model's date format when it sets one, read without querying: `getDateFormat()` asks the connection's grammar.
     */
    private function dateFormat(Model $model): ?string
    {
        $format = Sources::read($model, Model::class, 'dateFormat');

        return is_string($format) ? $format : null;
    }

    /**
     * The names of the global scopes on the model, sorted: a scope class's name, or the name a closure scope was added
     * under. They include the scopes of `#[ScopedBy]` and of traits, because building the model boots it. Soft deletes'
     * own scope is left out: `soft_deletes` says the same.
     *
     * @return list<string>
     */
    private function globalScopes(Model $model): array
    {
        $names = array_values(array_filter(
            array_map('strval', array_keys($model->getGlobalScopes())),
            fn (string $name): bool => $name !== SoftDeletingScope::class,
        ));
        sort($names);

        return $names;
    }

    /**
     * @return array<string, mixed>
     */
    private function relation(Model $model, string $name): array
    {
        /** @var Relation<Model, Model, mixed> $relation */
        $relation = $model->{$name}();

        $keys = match (true) {
            $relation instanceof MorphTo => [
                'foreign_key' => $relation->getForeignKeyName(),
                'morph_type' => $relation->getMorphType(),
            ],
            $relation instanceof BelongsTo => [
                'foreign_key' => $relation->getForeignKeyName(),
                'owner_key' => $relation->getOwnerKeyName(),
            ],
            $relation instanceof MorphOneOrMany => [
                'foreign_key' => $relation->getForeignKeyName(),
                'local_key' => $relation->getLocalKeyName(),
                'morph_type' => $relation->getMorphType(),
                'morph_class' => $relation->getMorphClass(),
            ],
            $relation instanceof HasOneOrMany => [
                'foreign_key' => $relation->getForeignKeyName(),
                'local_key' => $relation->getLocalKeyName(),
            ],
            $relation instanceof MorphToMany => [
                'foreign_pivot_key' => $relation->getForeignPivotKeyName(),
                'related_pivot_key' => $relation->getRelatedPivotKeyName(),
                'parent_key' => $relation->getParentKeyName(),
                'related_key' => $relation->getRelatedKeyName(),
                'morph_type' => $relation->getMorphType(),
                'morph_class' => $relation->getMorphClass(),
                'inverse' => $relation->getInverse(),
            ],
            $relation instanceof BelongsToMany => [
                'foreign_pivot_key' => $relation->getForeignPivotKeyName(),
                'related_pivot_key' => $relation->getRelatedPivotKeyName(),
                'parent_key' => $relation->getParentKeyName(),
                'related_key' => $relation->getRelatedKeyName(),
            ],
            $relation instanceof HasOneOrManyThrough => [
                'first_key' => $relation->getFirstKeyName(),
                'foreign_key' => $relation->getForeignKeyName(),
                'local_key' => $relation->getLocalKeyName(),
                'second_local_key' => $relation->getSecondLocalKeyName(),
                'through' => $relation->getParent()::class,
            ],
            default => [],
        };

        $pivot = $relation instanceof BelongsToMany ? [
            'table' => $relation->getTable(),
            'accessor' => $relation->getPivotAccessor(),
            'columns' => $relation->getPivotColumns(),
            'timestamps' => $relation->withTimestamps,
            'using' => $relation->getPivotClass(),
            'table_columns' => $this->columns($model, $relation->getTable()),
            'table_indexes' => $this->indexes($model, $relation->getTable()),
        ] : null;

        ksort($keys);

        return [
            'name' => $name,
            'kind' => class_basename($relation),
            'related' => $relation->getRelated()::class,
            'keys' => Sources::object($keys),
            'pivot' => $pivot,
            'source' => $this->sources->method($model, $name),
        ];
    }

    /**
     * @param  array<array-key, mixed>  $map
     * @return array<array-key, mixed>
     */
    private function sorted(array $map): array
    {
        ksort($map);

        return $map;
    }

    /**
     * What Laravel's `ModelInspector` finds on a model: its relations (name and related class) and the attributes that
     * exist only as accessors.
     *
     * `ModelInspector::inspect()` returns an array-accessible `ModelInfo` with loosely typed entries, so each entry is
     * checked here before it is used.
     *
     * @param  class-string<Model>  $class
     * @return array{relations: list<array{name: string, related: string}>, accessors: list<string>}
     */
    public function inspect(string $class): array
    {
        $info = $this->inspector->inspect($class);
        $found = ['relations' => [], 'accessors' => []];

        foreach (is_iterable($info['relations']) ? $info['relations'] : [] as $relation) {
            if (is_array($relation) && is_string($relation['name'] ?? null) && is_string($relation['related'] ?? null)) {
                $found['relations'][] = ['name' => $relation['name'], 'related' => $relation['related']];
            }
        }

        foreach (is_iterable($info['attributes']) ? $info['attributes'] : [] as $attribute) {
            if (is_array($attribute) && ($attribute['appended'] ?? null) !== null && is_string($attribute['name'] ?? null)) {
                $found['accessors'][] = $attribute['name'];
            }
        }

        return $found;
    }
}
