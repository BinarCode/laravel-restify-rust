<?php

namespace BinarCode\RestifyRustMigrate\Export;

use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Restify;
use Closure;
use Composer\InstalledVersions;
use Illuminate\Auth\Notifications\VerifyEmail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\ModelInspector;
use Illuminate\Database\Eloquent\Relations\Relation;
use Illuminate\Foundation\Application;
use Illuminate\Routing\Route;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Route as Router;
use Laravel\Mcp\Server\Registrar;
use Laravel\Sanctum\Http\Middleware\EnsureFrontendRequestsAreStateful;
use Laravel\Sanctum\Sanctum;
use ReflectionFunction;
use ReflectionProperty;
use Throwable;

/**
 * Builds `restify-manifest.json`: what a running Restify application is, for the Rust port's `restify:import`.
 *
 * The shape is described key by key in `php/docs/manifest.md` and checked by the JSON
 * Schema in `oracle/manifest.schema.json`. Bump {@see Manifest::VERSION} when a key changes meaning or goes
 * away; adding a key is not a breaking change.
 *
 * The manifest is deterministic: lists whose order has no meaning are sorted, so two exports of the same code are
 * byte for byte the same and a diff between two exports shows only what changed. It holds no absolute path, no
 * environment value outside `config('restify')` (whose secrets are redacted), and no result of an application
 * closure: closures are quoted from source, never called.
 */
final class Manifest
{
    /** The version of the manifest shape. */
    public const VERSION = 1;

    /** What replaces a secret config value. */
    public const REDACTED = '[redacted]';

    private readonly Sources $sources;

    private readonly RepositoryExporter $repositories;

    private readonly ModelExporter $models;

    public function __construct(string $root)
    {
        $this->sources = new Sources($root);
        $this->repositories = new RepositoryExporter($this->sources, new FieldExporter($this->sources));
        $this->models = new ModelExporter($this->sources, app(ModelInspector::class));
    }

    /**
     * @return array<string, mixed>
     */
    public function build(): array
    {
        Restify::ensureRepositoriesLoaded();

        $classes = Restify::$repositories;
        usort($classes, fn (string $a, string $b): int => [$a::uriKey(), $a] <=> [$b::uriKey(), $b]);

        $repositories = [];
        foreach ($classes as $class) {
            try {
                $repositories[] = $this->repositories->describe($class);
            } catch (Throwable $e) {
                $this->repositories->issue($class, 'repository', $e);
            }
        }

        $models = [];
        foreach ($this->modelClasses($classes) as $class) {
            try {
                $models[] = $this->models->describe($class);
            } catch (Throwable $e) {
                $this->repositories->issue(null, "models.{$class}", $e);
            }
        }

        return [
            'version' => self::VERSION,
            'app' => $this->app(),
            'models' => $models,
            'repositories' => $repositories,
            'issues' => $this->repositories->issues(),
            'sources' => Sources::object($this->sources->all()),
        ];
    }

    /**
     * What the last {@see Manifest::build()} could not read.
     *
     * @return list<array{repository: string|null, part: string, exception: string, message: string}>
     */
    public function issues(): array
    {
        return $this->repositories->issues();
    }

    /**
     * The manifest as JSON, the way `restify:export` writes it.
     *
     * @param  array<string, mixed>  $manifest
     */
    public static function encode(array $manifest, bool $pretty = false): string
    {
        $flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR;

        return json_encode($manifest, $pretty ? $flags | JSON_PRETTY_PRINT : $flags)."\n";
    }

    /**
     * @return array<string, mixed>
     */
    private function app(): array
    {
        $connection = app('db')->connection();

        return [
            'versions' => [
                'php' => PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION,
                'laravel' => Application::VERSION,
                'restify' => InstalledVersions::getPrettyVersion('binaryk/laravel-restify'),
            ],
            'database' => [
                'connection' => $connection->getName(),
                'driver' => $connection->getDriverName(),
            ],
            'config' => $this->config((array) config('restify')),
            'hashing' => ['driver' => config()->string('hashing.driver', '')],
            'sanctum' => class_exists(Sanctum::class) ? [
                'expiration' => is_numeric($expiration = config('sanctum.expiration')) ? (int) $expiration : null,
                'token_prefix' => config()->string('sanctum.token_prefix', ''),
                'stateful' => in_array(
                    EnsureFrontendRequestsAreStateful::class,
                    Router::getMiddlewareGroups()['api'] ?? [],
                    true,
                ),
            ] : null,
            'morph_map' => Sources::object($this->sorted(Relation::morphMap())),
            'routes' => $this->routes(),
            // `repositories` is sorted by URI key. Restify keeps the order they were registered in, and the MCP
            // server lists them in that order.
            'repository_order' => array_values(Restify::$repositories),
            'view_restify' => $this->viewRestify(),
            'verify_email' => $this->verifyEmail(),
            'mcp_servers' => $this->mcpServers(),
        ];
    }

    /**
     * The `viewRestify` gate, which `AuthorizeRestify` asks on every request when it is in `restify.middleware`.
     *
     * `defined` says whether the gate exists at all. `source` is the gate's closure when the application wrote it, and
     * null for the package's default gate, which lets nobody in. `check` is the callback given to `Restify::auth()`
     * when the application wrote one instead of the provider's, which asks the gate.
     *
     * @return array{defined: bool, source: string|null, check: string|null}
     */
    private function viewRestify(): array
    {
        $gate = Gate::abilities()['viewRestify'] ?? null;
        $check = Restify::$authUsing;

        return [
            'defined' => $gate !== null,
            'source' => $gate instanceof Closure ? $this->sources->span(new ReflectionFunction($gate)) : null,
            'check' => $check instanceof Closure ? $this->sources->span(new ReflectionFunction($check)) : null,
        ];
    }

    /**
     * The callbacks the application gave Laravel's `VerifyEmail` notification, which Restify's register endpoint sends:
     * `to_mail` is the one given to `VerifyEmail::toMailUsing()`, which writes the email, and `create_url` the one given
     * to `VerifyEmail::createUrlUsing()`, which builds the link. Each is null when the application set none.
     *
     * @return array{to_mail: string|null, create_url: string|null}
     */
    private function verifyEmail(): array
    {
        $span = fn (mixed $callback): ?string => $callback instanceof Closure
            ? $this->sources->span(new ReflectionFunction($callback))
            : null;

        return [
            'to_mail' => $span(VerifyEmail::$toMailCallback),
            'create_url' => $span(VerifyEmail::$createUrlCallback),
        ];
    }

    /**
     * The MCP servers registered with `Mcp::web()`, sorted by URI: each one's URI, server class and middleware.
     *
     * The server class is read from the route's closure without calling it. Servers registered with `Mcp::local()`
     * are listed by their handle, since they have no URI.
     *
     * @return array{web: list<array{uri: string, server: string, middleware: list<string>}>, local: list<string>}
     */
    private function mcpServers(): array
    {
        if (! class_exists(Registrar::class)) {
            return ['web' => [], 'local' => []];
        }

        $web = [];
        /** @var Route $route */
        foreach (Router::getRoutes()->getRoutes() as $route) {
            $uses = $route->getAction('uses');
            $server = $uses instanceof Closure ? ((new ReflectionFunction($uses))->getStaticVariables()['serverClass'] ?? null) : null;

            if (! is_string($server)) {
                continue;
            }

            $web[] = [
                'uri' => $route->uri(),
                'server' => $server,
                'middleware' => array_values(array_filter(
                    array_map(
                        fn (mixed $middleware): string => is_string($middleware) ? $middleware : 'Closure',
                        $route->gatherMiddleware(),
                    ),
                    // Laravel MCP's own protocol middleware, which every MCP route has.
                    fn (string $middleware): bool => ! str_starts_with($middleware, 'Laravel\\Mcp\\'),
                )),
            ];
        }
        usort($web, fn (array $a, array $b): int => $a['uri'] <=> $b['uri']);

        $local = array_keys((array) (new ReflectionProperty(Registrar::class, 'localServers'))->getValue(app(Registrar::class)));
        sort($local);

        return ['web' => $web, 'local' => $local];
    }

    /**
     * The resolved `config('restify')`, keys sorted, with every value whose key names a secret redacted.
     *
     * @param  array<array-key, mixed>  $config
     * @return array<array-key, mixed>
     */
    private function config(array $config): array
    {
        $resolved = [];

        foreach ($config as $key => $value) {
            $resolved[$key] = match (true) {
                is_string($key) && preg_match('/(^|_)(token|secret|password|key)$/i', $key) === 1 && $value !== null => self::REDACTED,
                is_array($value) => $this->config($value),
                default => $this->sources->value($value),
            };
        }

        return array_is_list($resolved) ? $resolved : $this->sorted($resolved);
    }

    /**
     * Every route Restify serves: the routes under `restify.base`, and the routes of Restify's own controllers
     * registered elsewhere (such as `Route::restifyAuth()`), sorted by URI and then method.
     *
     * @return list<array{uri: string, methods: list<string>, name: string|null, action: string, middleware: list<string>}>
     */
    private function routes(): array
    {
        $base = trim(config()->string('restify.base', ''), '/');
        $routes = [];

        /** @var Route $route */
        foreach (Router::getRoutes()->getRoutes() as $route) {
            $action = $route->getActionName();

            if (! str_starts_with($route->uri(), $base) && ! str_starts_with($action, 'Binaryk\\LaravelRestify\\')) {
                continue;
            }

            $routes[] = [
                'uri' => $route->uri(),
                'methods' => array_values(array_diff($route->methods(), ['HEAD'])),
                'name' => $route->getName(),
                'action' => $action,
                'middleware' => array_values(array_map(
                    fn (mixed $middleware): string => is_string($middleware) ? $middleware : 'Closure',
                    $route->gatherMiddleware(),
                )),
            ];
        }

        usort($routes, fn (array $a, array $b): int => [$a['uri'], $a['methods']] <=> [$b['uri'], $b['methods']]);

        return $routes;
    }

    /**
     * The repositories' models, the morph map's models, Restify's user model, and every model they relate to.
     *
     * @param  list<class-string<Repository>>  $repositories
     * @return list<class-string<Model>>
     */
    private function modelClasses(array $repositories): array
    {
        $pending = [
            ...array_map(fn (string $repository): string => $repository::guessModelClassName(), $repositories),
            ...array_values(Relation::morphMap()),
            config('restify.auth.user_model'),
        ];

        $found = [];
        while ($pending !== []) {
            $class = array_pop($pending);
            $class = is_string($class) ? ltrim($class, '\\') : '';

            if (isset($found[$class]) || ! is_subclass_of($class, Model::class)) {
                continue;
            }

            $found[$class] = true;

            try {
                foreach ($this->models->inspect($class)['relations'] as $relation) {
                    $pending[] = $relation['related'];
                }
            } catch (Throwable) {
                // ModelExporter reports the same failure as an issue when it describes this model.
            }
        }

        $classes = array_keys($found);
        sort($classes);

        return $classes;
    }

    /**
     * @template T
     *
     * @param  array<array-key, T>  $map
     * @return array<array-key, T>
     */
    private function sorted(array $map): array
    {
        ksort($map);

        return $map;
    }
}
