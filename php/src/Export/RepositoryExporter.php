<?php

namespace BinarCode\RestifyRustMigrate\Export;

use Binaryk\LaravelRestify\Actions\Action;
use Binaryk\LaravelRestify\Actions\DestructiveAction;
use Binaryk\LaravelRestify\Eager\RelatedCollection;
use Binaryk\LaravelRestify\Fields\BelongsTo;
use Binaryk\LaravelRestify\Fields\EagerField;
use Binaryk\LaravelRestify\Fields\Field;
use Binaryk\LaravelRestify\Fields\HasOne;
use Binaryk\LaravelRestify\Filters\Filter;
use Binaryk\LaravelRestify\Filters\MatchesCollection;
use Binaryk\LaravelRestify\Filters\MatchFilter;
use Binaryk\LaravelRestify\Filters\SearchableFilter;
use Binaryk\LaravelRestify\Filters\SearchablesCollection;
use Binaryk\LaravelRestify\Getters\Getter;
use Binaryk\LaravelRestify\Http\Requests\ActionRequest;
use Binaryk\LaravelRestify\Http\Requests\GetterRequest;
use Binaryk\LaravelRestify\Http\Requests\RepositoryIndexRequest;
use Binaryk\LaravelRestify\Http\Requests\RepositoryShowRequest;
use Binaryk\LaravelRestify\Http\Requests\RepositoryStoreBulkRequest;
use Binaryk\LaravelRestify\Http\Requests\RepositoryStoreRequest;
use Binaryk\LaravelRestify\Http\Requests\RepositoryUpdateBulkRequest;
use Binaryk\LaravelRestify\Http\Requests\RepositoryUpdateRequest;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\MCP\Requests\McpIndexRequest;
use Binaryk\LaravelRestify\MCP\Requests\McpShowRequest;
use Binaryk\LaravelRestify\MCP\Requests\McpStoreBulkRequest;
use Binaryk\LaravelRestify\MCP\Requests\McpStoreRequest;
use Binaryk\LaravelRestify\MCP\Requests\McpUpdateBulkRequest;
use Binaryk\LaravelRestify\MCP\Requests\McpUpdateRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Closure;
use Illuminate\Support\Facades\Gate;
use ReflectionClass;
use ReflectionMethod;
use ReflectionProperty;
use RuntimeException;
use Throwable;

/**
 * Describes a repository as the manifest's `Repository` object.
 *
 * The field lists are what the package's own `Repository::collectFields()` returns for a request of each kind. The
 * request is built here, with no user and no route. Matches, sorts and searchables are the definitions the package's
 * collectors start from. The collectors then keep only what the current request asks for and may see; that last
 * step runs the application's closures, so it is left out and the closures are quoted instead.
 *
 * A part that throws (for example a `fields()` that reads `$request->user()->id` while it builds the list) is left
 * `null` and reported in the manifest's `issues`, and the export goes on.
 */
final class RepositoryExporter
{
    /**
     * The request each field view is collected with.
     *
     * @var array<string, class-string<RestifyRequest>>
     */
    public const VIEWS = [
        'index' => RepositoryIndexRequest::class,
        'show' => RepositoryShowRequest::class,
        'store' => RepositoryStoreRequest::class,
        'update' => RepositoryUpdateRequest::class,
        'store_bulk' => RepositoryStoreBulkRequest::class,
        'update_bulk' => RepositoryUpdateBulkRequest::class,
        'mcp_index' => McpIndexRequest::class,
        'mcp_show' => McpShowRequest::class,
        'mcp_store' => McpStoreRequest::class,
        'mcp_update' => McpUpdateRequest::class,
        'mcp_store_bulk' => McpStoreBulkRequest::class,
        'mcp_update_bulk' => McpUpdateBulkRequest::class,
    ];

    /**
     * @var list<array{repository: string|null, part: string, exception: string, message: string}>
     */
    private array $issues = [];

    public function __construct(
        private readonly Sources $sources,
        private readonly FieldExporter $fields,
    ) {}

    /**
     * @param  class-string<Repository>  $class
     * @return array<string, mixed>
     */
    public function describe(string $class): array
    {
        $repository = $class::resolveWith($class::newModel());
        $index = $this->request(RepositoryIndexRequest::class, $class);

        // Each distinct field is described once. A view lists the positions of its fields in `fields`.
        $fields = [];
        $views = [];
        foreach (self::VIEWS as $view => $request) {
            $described = $this->attempt($class, "views.{$view}", fn () => $this->describeFields(
                $repository->collectFields($this->request($request, $class)),
            ));

            if ($described === null) {
                $views[$view] = null;

                continue;
            }

            $views[$view] = [];
            foreach ($described as $field) {
                $position = array_search($field, $fields, false);

                if ($position === false) {
                    $fields[] = $field;
                    $position = array_key_last($fields);
                }

                $views[$view][] = (int) $position;
            }
        }

        $model = $class::newModel();
        $policy = Gate::getPolicyFor($model);

        return [
            'class' => $class,
            'file' => $this->sources->relative((new ReflectionClass($class))->getFileName()),
            'uri_key' => $class::uriKey(),
            'type' => $this->attempt($class, 'type', fn () => $this->type($repository, $index)),
            'model' => $model::class,
            'traits' => Sources::traits($class),
            'static' => $this->statics($class),
            'methods' => $this->sources->appMethods($class, Repository::class),
            'fields' => $fields,
            'views' => $views,
            'related' => $this->attempt($class, 'related', fn () => $this->related($class)),
            'matches' => $this->attempt($class, 'matches', fn () => $this->matches($class, $repository, $index)),
            'sorts' => $this->attempt($class, 'sorts', fn () => $this->sorts($class, $repository, $index)),
            'searchables' => $this->attempt($class, 'searchables', fn () => $this->searchables($class, $repository, $index)),
            'actions' => $this->attempt($class, 'actions', fn () => array_map(
                fn (mixed $action): array => $this->action($action),
                $repository->resolveActions($this->request(ActionRequest::class, $class))->values()->all(),
            )),
            'getters' => $this->attempt($class, 'getters', fn () => array_map(
                fn (mixed $getter): array => $this->getter($getter),
                $repository->resolveGetters($this->request(GetterRequest::class, $class))->values()->all(),
            )),
            'filters' => $this->attempt($class, 'filters', fn () => $this->advancedFilters($repository, $index)),
            'policy' => is_object($policy) ? [
                'class' => $policy::class,
                'file' => $this->sources->relative((new ReflectionClass($policy))->getFileName()),
                'methods' => $this->sources->appMethods($policy),
            ] : null,
        ];
    }

    /**
     * Everything that could not be read, in the order it happened.
     *
     * @return list<array{repository: string|null, part: string, exception: string, message: string}>
     */
    public function issues(): array
    {
        return $this->issues;
    }

    /**
     * Records why a part could not be read.
     */
    public function issue(?string $repository, string $part, Throwable $e): void
    {
        $this->issues[] = [
            'repository' => $repository,
            'part' => $part,
            'exception' => $e::class,
            'message' => $this->sources->withoutRoot($e->getMessage()),
        ];
    }

    /**
     * @param  iterable<mixed>  $fields
     * @return list<array<string, mixed>>
     */
    private function describeFields(iterable $fields): array
    {
        $described = [];

        foreach ($fields as $field) {
            if ($field instanceof Field) {
                $described[] = $this->fields->describe($field);
            }
        }

        return $described;
    }

    /**
     * A request of the given kind for the repository's URL, with no user and no input.
     *
     * @template T of RestifyRequest
     *
     * @param  class-string<T>  $request
     * @param  class-string<Repository>  $repository
     * @return T
     */
    private function request(string $request, string $repository): RestifyRequest
    {
        $instance = $request::create('/'.trim(config()->string('restify.base', ''), '/').'/'.$repository::uriKey());
        $instance->setUserResolver(fn () => null);

        return $instance;
    }

    /**
     * The `type` of every resource, as `Repository::getType()` gives it, unless the application overrides it.
     */
    private function type(Repository $repository, RestifyRequest $request): ?string
    {
        $method = new ReflectionMethod($repository, 'getType');

        if ($this->sources->isAppFile($method->getFileName())) {
            throw new RuntimeException('getType() is overridden by the application: read it from the quoted method.');
        }

        $type = $method->invoke($repository, $request);

        return is_string($type) ? $type : null;
    }

    /**
     * Every public static property, sorted by name. A property declared without a default and never set is `null`.
     *
     * @param  class-string<Repository>  $class
     * @return array<array-key, mixed>|object
     */
    private function statics(string $class): array|object
    {
        $statics = [];

        foreach ((new ReflectionClass($class))->getProperties(ReflectionProperty::IS_STATIC) as $property) {
            if ($property->isPublic()) {
                $statics[$property->getName()] = $property->isInitialized()
                    ? $this->sources->value($property->getValue())
                    : null;
            }
        }

        ksort($statics);

        return Sources::object($statics);
    }

    /**
     * The entries of `include()` (by default `related()`, by default `$related`), in their order, keyed as the
     * package keys them for `?related=`.
     *
     * @param  class-string<Repository>  $class
     * @return list<array<string, mixed>>
     */
    private function related(string $class): array
    {
        $related = [];

        foreach (RelatedCollection::make($class::include())->intoAssoc() as $key => $value) {
            $related[] = match (true) {
                $value instanceof EagerField => [
                    'key' => (string) $key,
                    'kind' => 'field',
                    'relation' => $value->relation,
                    'field' => $this->fields->describe($value),
                    'using' => null,
                ],
                is_string($value) => [
                    'key' => (string) $key,
                    'kind' => 'relation',
                    'relation' => $value,
                    'field' => null,
                    'using' => null,
                ],
                default => [
                    'key' => (string) $key,
                    'kind' => 'callback',
                    'relation' => null,
                    'field' => null,
                    'using' => $this->sources->option($value),
                ],
            };
        }

        return $related;
    }

    /**
     * `matches()` merged with the matchable fields, as `collectMatches()` starts from.
     *
     * @param  class-string<Repository>  $class
     * @return list<array<string, mixed>>
     */
    private function matches(string $class, Repository $repository, RestifyRequest $request): array
    {
        $filters = (new MatchesCollection($class::matches()))->merge($class::collectFieldMatches($request, $repository));
        $matches = [];

        foreach ($filters as $filter) {
            if ($filter instanceof MatchFilter) {
                $matches[] = [
                    ...$this->filter($filter),
                    'type' => $filter->type,
                    'using' => $this->sources->option(Sources::read($filter, MatchFilter::class, 'resolver')),
                ];
            }
        }

        return $matches;
    }

    /**
     * Every column a client may sort by: `sorts()`, the sortable fields, and the sortable `BelongsTo` / `HasOne`
     * related fields, which sort by a column of the related table.
     *
     * The package asks a field whether it is sortable with `isSortable()`, which runs the field's closure when it has
     * one, so the field's sortable column is read from its property instead.
     *
     * @param  class-string<Repository>  $class
     * @return list<array<string, mixed>>
     */
    private function sorts(string $class, Repository $repository, RestifyRequest $request): array
    {
        $sorts = [];

        foreach ($class::sorts() as $key => $definition) {
            $sorts[] = [
                'column' => is_int($key) ? (is_string($definition) ? $definition : null) : $key,
                'origin' => 'repository',
                'relation' => null,
                'using' => is_int($key) ? null : $this->sources->option($definition),
            ];
        }

        foreach ($repository->collectFields($request) as $field) {
            $column = $field instanceof Field ? Sources::read($field, Field::class, 'sortableColumn') : null;

            if ($field instanceof Field && $column !== null) {
                $key = $field->getAttribute();

                $sorts[] = [
                    'column' => is_string($key) ? $key : null,
                    'origin' => 'field',
                    'relation' => null,
                    'using' => is_string($column) ? null : $this->sources->option($column),
                ];
            }
        }

        foreach (RelatedCollection::make($class::include())->intoAssoc() as $key => $field) {
            if (! $field instanceof BelongsTo && ! $field instanceof HasOne) {
                continue;
            }

            $column = Sources::read($field, Field::class, 'sortableColumn');

            if ($column !== null) {
                $sorts[] = [
                    'column' => is_string($column) ? $field->qualifySortable($request) : (string) $key,
                    'origin' => 'related',
                    'relation' => $field->relation,
                    'using' => is_string($column) ? null : $this->sources->option($column),
                ];
            }
        }

        return $sorts;
    }

    /**
     * `searchables()` with the searchable fields and the searchable `BelongsTo` related fields, as
     * `collectSearchables()` builds them, without its check that the client may see each related repository.
     *
     * @param  class-string<Repository>  $class
     * @return list<array<string, mixed>>
     */
    private function searchables(string $class, Repository $repository, RestifyRequest $request): array
    {
        $items = [...$class::searchables(), ...$class::collectFieldSearchables($request, $repository)->values()->all()];

        foreach (RelatedCollection::make($class::include())->intoAssoc() as $field) {
            if ($field instanceof BelongsTo && $field->isSearchable()) {
                $filter = new SearchableFilter;
                $filter->setRepository($repository);
                $items[] = $filter->usingBelongsTo($field);
            }
        }

        $searchables = [];

        foreach ((new SearchablesCollection($items))->all() as $filter) {
            if ($filter instanceof Filter) {
                $searchables[] = [
                    ...$this->filter($filter),
                    'relation' => $filter instanceof SearchableFilter && $filter->hasBelongsTo()
                        ? $filter->belongsToField->relation
                        : null,
                    'using' => $this->sources->option(Sources::read($filter, SearchableFilter::class, 'customClosure')),
                ];
            }
        }

        return $searchables;
    }

    /**
     * The filters of `filters()`, in order, each with what `GET /{repository}/filters` lists for a guest and the code
     * that applies it.
     *
     * @return list<array<string, mixed>>
     */
    private function advancedFilters(Repository $repository, RestifyRequest $request): array
    {
        $filters = [];

        foreach ($repository->filters($request) as $filter) {
            if (! $filter instanceof Filter) {
                continue;
            }

            $filters[] = [
                'class' => $filter::class,
                'file' => $this->sources->relative((new ReflectionClass($filter))->getFileName()),
                'key' => $filter::uriKey(),
                'listing' => json_decode((string) json_encode($filter), true),
                'can_see' => $this->sources->option($filter->canSeeCallback),
                'filter' => $this->sources->method($filter, 'filter'),
                'methods' => $this->sources->appMethods($filter, Filter::class),
            ];
        }

        return $filters;
    }

    /**
     * @return array{column: string|null, class: string, can_see: array<string, mixed>|null}
     */
    private function filter(Filter $filter): array
    {
        return [
            'column' => $filter->column,
            'class' => $filter::class,
            'can_see' => $this->sources->option($filter->canSeeCallback),
        ];
    }

    /**
     * @return array<string, mixed>
     */
    private function action(mixed $action): array
    {
        if (! $action instanceof Action) {
            return ['kind' => 'callback', 'using' => $this->sources->option($action)];
        }

        return [
            'kind' => 'action',
            'class' => $action::class,
            'file' => $this->sources->relative((new ReflectionClass($action))->getFileName()),
            'uri_key' => $action->uriKey(),
            'name' => $action->name(),
            'standalone' => $action->isStandalone(),
            'destructive' => $action instanceof DestructiveAction,
            ...$this->runnable($action, Action::class),
        ];
    }

    /**
     * @return array<string, mixed>
     */
    private function getter(mixed $getter): array
    {
        if (! $getter instanceof Getter) {
            return ['kind' => 'callback', 'using' => $this->sources->option($getter)];
        }

        return [
            'kind' => 'getter',
            'class' => $getter::class,
            'file' => $this->sources->relative((new ReflectionClass($getter))->getFileName()),
            'uri_key' => $getter->uriKey(),
            'name' => $getter->name(),
            'excluded_middleware' => $getter->excludedMiddleware(),
            ...$this->runnable($getter, Getter::class),
        ];
    }

    /**
     * What actions and getters share: where they show, their rules, their gates and their code.
     *
     * @param  class-string  $base
     * @return array<string, mixed>
     */
    private function runnable(Action|Getter $runnable, string $base): array
    {
        $rules = [];
        foreach ($runnable->rules() as $attribute => $rule) {
            $rules[$attribute] = $this->fields->rules(is_array($rule) ? $rule : [$rule]);
        }
        ksort($rules);

        return [
            'show_on_index' => $this->sources->toggle($runnable->showOnIndex),
            'show_on_show' => $this->sources->toggle($runnable->showOnShow),
            'rules' => Sources::object($rules),
            'can_see' => $this->sources->option($runnable->canSeeCallback),
            'can_run' => $this->sources->option($runnable->runCallback),
            'handle' => $this->sources->method($runnable, 'handle'),
            'methods' => $this->sources->appMethods($runnable, $base),
        ];
    }

    /**
     * Runs one part of the description, or records why it failed and returns null.
     *
     * @template T
     *
     * @param  Closure(): T  $part
     * @return T|null
     */
    private function attempt(?string $repository, string $name, Closure $part): mixed
    {
        try {
            return $part();
        } catch (Throwable $e) {
            $this->issue($repository, $name, $e);

            return null;
        }
    }
}
