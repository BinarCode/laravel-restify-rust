<?php

namespace BinarCode\RestifyRustMigrate\Export;

use Binaryk\LaravelRestify\Fields\BelongsTo;
use Binaryk\LaravelRestify\Fields\BelongsToMany;
use Binaryk\LaravelRestify\Fields\EagerField;
use Binaryk\LaravelRestify\Fields\Field;
use Binaryk\LaravelRestify\Fields\File;
use Binaryk\LaravelRestify\Fields\OrganicField;
use Closure;
use Illuminate\Validation\Rules\Dimensions;
use Illuminate\Validation\Rules\Exists;
use Illuminate\Validation\Rules\In;
use Illuminate\Validation\Rules\NotIn;
use Illuminate\Validation\Rules\Unique;
use ReflectionFunction;
use Stringable;

/**
 * Describes one field as the manifest's `Field` object, from the field's properties alone.
 *
 * Nothing here calls a method that could run a closure the application gave the field: `isShownOnIndex()`,
 * `isSortable()` and `authorize()` all may, so their inputs are read from the properties instead, and every closure
 * is reported as a reference to its source.
 */
final class FieldExporter
{
    /**
     * Laravel rule objects whose string form is the rule string. Other rule objects are reported by class only,
     * because their `__toString` may be the application's code. A database rule with a query closure
     * (`Rule::unique(..)->where(fn ..)`) is reported by class only too, because its string form drops the closure.
     */
    private const STRINGABLE_RULES = [
        Dimensions::class,
        Exists::class,
        In::class,
        NotIn::class,
        Unique::class,
    ];

    /**
     * The closure-valued options, by manifest key: the class that declares the property, and the property.
     *
     * @var array<string, array{class-string, string}>
     */
    private const CALLBACKS = [
        'after_store' => [Field::class, 'afterStoreCallback'],
        'after_update' => [Field::class, 'afterUpdateCallback'],
        'can_patch' => [OrganicField::class, 'canPatchCallback'],
        'can_see' => [OrganicField::class, 'canSeeCallback'],
        'can_store' => [OrganicField::class, 'canStoreCallback'],
        'can_update' => [OrganicField::class, 'canUpdateCallback'],
        'can_update_bulk' => [OrganicField::class, 'canUpdateBulkCallback'],
        'fill_callback' => [Field::class, 'fillCallback'],
        'index_callback' => [Field::class, 'indexCallback'],
        'resolve_callback' => [Field::class, 'resolveCallback'],
        'show_callback' => [Field::class, 'showCallback'],
        'store_bulk_callback' => [Field::class, 'storeBulkCallback'],
        'store_callback' => [Field::class, 'storeCallback'],
        'tool_schema' => [Field::class, 'toolInputSchemaCallback'],
        'update_callback' => [Field::class, 'updateCallback'],
    ];

    /**
     * The closure-valued options of a many-to-many field (`BelongsToMany`, `MorphToMany`), as in `CALLBACKS`.
     *
     * @var array<string, array{class-string, string}>
     */
    private const ATTACH_CALLBACKS = [
        'attach_callback' => [BelongsToMany::class, 'attachCallback'],
        'can_attach' => [BelongsToMany::class, 'canAttachCallback'],
        'can_detach' => [BelongsToMany::class, 'canDetachCallback'],
        'can_sync' => [BelongsToMany::class, 'canSyncCallback'],
        'detach_callback' => [BelongsToMany::class, 'detachCallback'],
    ];

    public function __construct(private readonly Sources $sources) {}

    /**
     * @return array<string, mixed>
     */
    public function describe(Field $field): array
    {
        $read = fn (string $property): mixed => Sources::read($field, Field::class, $property);

        $callbacks = [];
        $options = $field instanceof BelongsToMany ? [...self::CALLBACKS, ...self::ATTACH_CALLBACKS] : self::CALLBACKS;
        foreach ($options as $key => [$class, $property]) {
            if (($option = $this->sources->option(Sources::read($field, $class, $property))) !== null) {
                $callbacks[$key] = $option;
            }
        }

        $key = $field->getAttribute();

        return [
            'attribute' => is_string($field->attribute) ? $field->attribute : null,
            'key' => is_string($key) ? $key : null,
            'class' => $field::class,
            'computed' => $this->sources->option($read('computedCallback')),
            'relation' => $field instanceof EagerField ? [
                'name' => $field->relation,
                'repository' => $field->repositoryClass,
            ] : null,
            'rules' => [
                'store' => $this->rules($field->getStoringRules()),
                'update' => $this->rules($field->getUpdatingRules()),
                'store_bulk' => $this->rules($field->getStoringBulkRules()),
                'update_bulk' => $this->rules($field->getUpdatingBulkRules()),
            ],
            'messages' => Sources::object($this->sorted(array_map('strval', array_filter($field->messages, 'is_scalar')))),
            'hidden' => $this->sources->toggle($field->hiddenCallback),
            'readonly' => $this->sources->toggle($field->readonlyCallback),
            'show_on_index' => $this->sources->toggle($field->showOnIndex),
            'show_on_show' => $this->sources->toggle($field->showOnShow),
            'show_on_mcp' => $this->sources->toggle($field->showOnMcp),
            'hide_from_mcp' => $this->sources->toggle($field->hideFromMcpCallback),
            'searchable' => $this->query($read('searchableColumn'), $read('searchableType')),
            'matchable' => $this->query($read('matchableColumn'), $read('matchableType')),
            'sortable' => $this->query($read('sortableColumn'), null),
            'search_columns' => $field instanceof BelongsTo ? $this->sources->value($field->searchablesAttributes) : null,
            'default' => $this->sources->option($read('defaultCallback')),
            'value' => $this->sources->option($read('valueCallback')),
            'fill_default' => $this->sources->option($read('fillDefaultCallback')),
            'description' => $this->sources->option($field->descriptionCallback),
            'action' => $field->actionHandler ? $field->actionHandler::class : null,
            'callbacks' => Sources::object($this->sorted($callbacks)),
            'pivots' => $field instanceof BelongsToMany ? array_map(
                fn (Field $pivot): array => $this->describe($pivot),
                array_values(array_filter($field->pivotFields, fn (mixed $pivot): bool => $pivot instanceof Field)),
            ) : null,
        ] + ($field instanceof File ? ['file' => $this->file($field)] : []);
    }

    /**
     * How a File or Image field stores its upload: the disk and folder, the name (`storeAs`), the columns that keep the
     * original name and size, whether a new upload or a delete removes the old file (`prunable`), whether clients may
     * remove it (`deletable`), the application's own storage code (`store`, `null` when the field stores the upload
     * itself), and how it is shown (`url`: `full`, `temporary`, or `null` for the stored path).
     *
     * @return array<string, mixed>
     */
    private function file(File $field): array
    {
        $store = $field->storageCallback;
        $resolve = Sources::read($field, Field::class, 'resolveCallback');
        $resolvedByPackage = $resolve instanceof Closure && ! $this->sources->isAppFile((new ReflectionFunction($resolve))->getFileName());

        return [
            'disk' => $field->getStorageDisk(),
            'path' => $field->getStorageDir(),
            'store_as' => $this->sources->option($field->storeAs),
            'original_name' => $field->originalNameColumn,
            'size' => $field->sizeColumn,
            'prunable' => $field->isPrunable(),
            'deletable' => $field->isDeletable(),
            'store' => match (true) {
                is_array($store) && is_object($store[0] ?? null) => ['kind' => 'object', 'class' => $store[0]::class],
                $store instanceof Closure && ! $this->sources->isAppFile((new ReflectionFunction($store))->getFileName()) => null,
                default => $this->sources->option($store),
            },
            'url' => match (true) {
                ! $resolvedByPackage => null,
                array_key_exists('expiration', (new ReflectionFunction($resolve))->getClosureUsedVariables()) => 'temporary',
                default => 'full',
            },
        ];
    }

    /**
     * A query capability (search, match or sort): `null` when off, otherwise the column and type, or the closure
     * or filter object that replaces the column.
     *
     * @return array{column: string|null, type: string|null, using: array<string, mixed>|null}|null
     */
    private function query(mixed $column, mixed $type): ?array
    {
        if ($column === null) {
            return null;
        }

        return [
            'column' => is_string($column) ? $column : null,
            'type' => is_string($type) ? $type : null,
            'using' => is_string($column) ? null : $this->sources->option($column),
        ];
    }

    /**
     * Rule strings as they are. A rule object becomes `{kind: object, class, string}`, a closure `{kind: closure}`.
     *
     * @param  array<array-key, mixed>  $rules
     * @return list<mixed>
     */
    public function rules(array $rules): array
    {
        return array_values(array_map(function (mixed $rule): mixed {
            if (is_string($rule) || ! is_object($rule) || $rule instanceof Closure) {
                return is_string($rule) ? $rule : $this->sources->option($rule);
            }

            return [
                'kind' => 'object',
                'class' => $rule::class,
                'string' => $rule instanceof Stringable
                    && in_array($rule::class, self::STRINGABLE_RULES, true)
                    && ! (method_exists($rule, 'queryCallbacks') && $rule->queryCallbacks() !== [])
                    ? (string) $rule
                    : null,
            ];
        }, $rules));
    }

    /**
     * @param  array<array-key, string>  $map
     * @return array<array-key, string>
     */
    private function sorted(array $map): array
    {
        ksort($map);

        return $map;
    }
}
