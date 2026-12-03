<?php

namespace BinarCode\RestifyRustMigrate\Commands;

use BinarCode\RestifyRustMigrate\Oracle\Recorder;
use BinarCode\RestifyRustMigrate\Oracle\ScenarioGenerator;
use Closure;
use Illuminate\Auth\AuthManager;
use Illuminate\Console\Command;
use Illuminate\Console\ConfirmableTrait;
use Illuminate\Container\Container;
use Illuminate\Contracts\Auth\Authenticatable;
use Illuminate\Contracts\Events\Dispatcher;
use Illuminate\Contracts\Http\Kernel;
use Illuminate\Database\Connection;
use Illuminate\Database\DatabaseManager;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\Facade;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;
use Illuminate\Support\Str;
use InvalidArgumentException;
use Laravel\Sanctum\NewAccessToken;
use Throwable;

/**
 * Records what this application's Restify API answers, as cassettes that Restify for Rust replays.
 *
 * Each scenario runs inside one database transaction that is rolled back at the end. Each step is sent to a new
 * copy of the application, through its HTTP kernel and its real middleware. The guide is
 * `php/docs/recording.md`. The cassette format is in `oracle/README.md`.
 *
 * @phpstan-import-type Scenario from Recorder
 * @phpstan-import-type Cassette from Recorder
 */
class RecordCommand extends Command
{
    use ConfirmableTrait;

    protected $signature = 'restify:record
        {--scenarios= : A scenario file, or a directory of them. Without it, the generated read-only scenarios are recorded}
        {--output=restify-oracle/cassettes : The directory the cassettes are written to}
        {--generate : Write the generated scenarios to --scenarios (default: restify-oracle/scenarios) so you can edit them, then stop}
        {--as=* : The user to send the requests as: an id or an email. Repeat it to send every step as each user. A scenario file with its own authorization header keeps it}
        {--database= : The database connection to read (default: the default connection)}
        {--allow-writes : Allow scenarios with steps other than GET. Their changes are still rolled back}
        {--force : Run in production without asking}';

    protected $description = 'Record what the Restify API answers, as cassettes for Restify for Rust to replay.';

    /** Where `--generate` writes the scenarios when `--scenarios` is not given. */
    public const SCENARIOS = 'restify-oracle/scenarios';

    /** A placeholder for a user's token in a header value, such as `{{token:ada@example.com}}`. */
    public const TOKEN_PLACEHOLDER = '/\{\{token:([^}]+)\}\}/';

    /** @var (Closure(): Application)|null */
    private static ?Closure $createApplication = null;

    /**
     * Changes how the application that serves each step is built. The callback must return a new, bootstrapped
     * application each time. By default it is built from the application's own `bootstrap/app.php`, as Laravel's
     * `CreatesApplication` test trait does. Pass null to go back to the default.
     *
     * @param  (Closure(): Application)|null  $callback
     */
    public static function createApplicationUsing(?Closure $callback): void
    {
        self::$createApplication = $callback;
    }

    public function handle(): int
    {
        if (! $this->confirmToProceed()) {
            return self::FAILURE;
        }

        $name = $this->stringOption('database') ?? $this->databases()->getDefaultConnection();
        $connection = $this->databases()->connection($name);

        $this->components->info(sprintf(
            'Reading the database connection [%s] (%s, database [%s]). Each scenario runs in a transaction that is rolled back, with debug mode off.',
            $name,
            $connection->getDriverName(),
            $connection->getDatabaseName(),
        ));

        try {
            $users = $this->users();

            if ($this->option('generate')) {
                $this->writeScenarios($this->generate($users, auth: true));

                return self::SUCCESS;
            }

            $scenarios = $this->stringOption('scenarios') === null
                ? array_values(array_map(fn (array $scenario): array => Recorder::scenario(json_encode($scenario, JSON_THROW_ON_ERROR)), $this->generate($users)))
                : array_map(fn (array $scenario): array => $this->asUsers($scenario, $users), $this->readScenarios($this->absolute($this->stringOption('scenarios'))));
        } catch (InvalidArgumentException $exception) {
            $this->components->error($exception->getMessage());

            return self::FAILURE;
        }

        $output = $this->absolute($this->stringOption('output') ?? 'restify-oracle/cassettes');
        is_dir($output) || mkdir($output, 0755, true);

        $failed = 0;
        foreach ($scenarios as $scenario) {
            $failed += $this->record($scenario, $name, $output) ? 0 : 1;
        }

        if ($failed > 0) {
            $this->components->error("{$failed} of ".count($scenarios).' scenarios were not recorded. The reasons are above.');

            return self::FAILURE;
        }

        $this->components->info(count($scenarios)." cassettes written to [{$output}].");

        return self::SUCCESS;
    }

    /**
     * The `--as` users, each checked to exist.
     *
     * @return list<string>
     *
     * @throws InvalidArgumentException When a user does not exist.
     */
    private function users(): array
    {
        $users = array_values(array_filter((array) $this->option('as'), is_string(...)));
        array_map($this->user(...), $users);

        return $users;
    }

    /**
     * A scenario file sent as the `--as` users, as the generated scenarios are. A scenario that names its own users, or
     * none, with an `authorization` header anywhere (`null` for a guest), is kept as it is.
     *
     * @param  Scenario  $scenario
     * @param  list<string>  $users
     * @return Scenario
     */
    private function asUsers(array $scenario, array $users): array
    {
        $named = array_key_exists('authorization', $scenario['headers'])
            || array_filter($scenario['steps'], fn (array $step): bool => array_key_exists('authorization', $step['request']['headers'])) !== [];

        if ($users === [] || $named) {
            return $scenario;
        }

        return [...$scenario, ...ScenarioGenerator::asUsers($scenario['headers'], $scenario['steps'], $users)];
    }

    /**
     * @param  list<string>  $users
     * @param  bool  $auth  Also generate the scenario of the login and register routes, whose steps are POSTs.
     * @return array<string, array<string, mixed>>
     */
    private function generate(array $users, bool $auth = false): array
    {
        if ($users === []) {
            $this->components->warn('No --as user: the generated requests carry no token, so routes behind auth:sanctum answer 401.');
        }

        return (new ScenarioGenerator(
            $users,
            now()->utc()->startOfSecond()->toIso8601ZuluString(),
            fn (string $reason) => $this->components->warn($reason),
            $auth,
        ))->generate();
    }

    /**
     * Writes each generated scenario to its own file, and keeps the files that already exist.
     *
     * @param  array<string, array<string, mixed>>  $scenarios
     */
    private function writeScenarios(array $scenarios): void
    {
        $directory = $this->absolute($this->stringOption('scenarios') ?? self::SCENARIOS);
        is_dir($directory) || mkdir($directory, 0755, true);

        foreach ($scenarios as $name => $scenario) {
            $file = "{$directory}/{$name}.json";

            if (file_exists($file)) {
                $this->components->twoColumnDetail($file, '<fg=yellow>kept: it exists already. Delete it to generate it again</>');

                continue;
            }

            file_put_contents($file, Recorder::encode($scenario));
            $this->components->twoColumnDetail($file, '<fg=green>written</>');
        }

        // A scenario with a step other than GET, such as `auth`'s register, is recorded only with
        // --allow-writes, so the command to copy says it.
        $writes = array_filter($scenarios, fn (array $scenario): bool => array_filter(
            $scenario['steps'] ?? [],
            fn (array $step): bool => strtoupper($step['request']['method'] ?? 'GET') !== 'GET',
        ) !== []);
        $allowWrites = $writes === [] ? '' : ' --allow-writes';

        $this->components->info("Edit the scenarios if you need to, then record them: php artisan restify:record --scenarios={$directory}{$allowWrites}");
    }

    /**
     * @return list<Scenario>
     *
     * @throws InvalidArgumentException When there is no scenario file, or one is not a scenario.
     */
    private function readScenarios(string $path): array
    {
        $files = is_dir($path) ? (glob("{$path}/*.json") ?: []) : (is_file($path) ? [$path] : []);

        if ($files === []) {
            throw new InvalidArgumentException("No scenario file at [{$path}].");
        }

        return array_map(function (string $file): array {
            try {
                return Recorder::scenario((string) file_get_contents($file), dirname($file));
            } catch (Throwable $exception) {
                throw new InvalidArgumentException("The scenario [{$file}] is not valid: {$exception->getMessage()}");
            }
        }, $files);
    }

    /**
     * Records one scenario inside a transaction that is rolled back, then writes its cassette. When the scenario
     * cannot be recorded, says why and returns false.
     *
     * @param  Scenario  $scenario
     */
    private function record(array $scenario, string $name, string $output): bool
    {
        $this->newLine();
        $this->components->twoColumnDetail("<fg=cyan>{$scenario['scenario']}</>", count($scenario['steps']).' steps');

        $writes = array_filter($scenario['steps'], fn (array $step): bool => $step['request']['method'] !== 'GET');

        if ($writes !== [] && ! $this->option('allow-writes')) {
            $this->components->error('Skipped: it has steps other than GET ('.implode(', ', array_column($writes, 'id')).'). Pass --allow-writes to record it. Its changes are rolled back.');

            return false;
        }

        $connection = $this->databases()->connection($name);
        $tokens = [];

        $connection->flushQueryLog();
        $connection->enableQueryLog();
        $connection->beginTransaction();

        try {
            foreach ($this->placeholders($scenario) as $user) {
                $tokens[$user] = $this->token($user);
            }

            $cassette = (new Recorder(
                fn (): Kernel => $this->freshKernel($name, $connection, $scenario['config'] ?? []),
                fn (array $headers): array => array_map(fn (string $value): string => (string) preg_replace_callback(
                    self::TOKEN_PLACEHOLDER,
                    fn (array $match): string => $tokens[$match[1]],
                    $value,
                ), $headers),
            ))->record($scenario);
        } catch (Throwable $exception) {
            $this->components->error("Not recorded: {$exception->getMessage()}");

            return false;
        } finally {
            $connection->rollBack(0);
            $queries = array_column($connection->getQueryLog(), 'query');
            $connection->disableQueryLog();
            $connection->flushQueryLog();
            $this->restoreApplication();
            // The steps' applications set their own event dispatcher and reconnector on the shared connection.
            // Dropping it makes the next scenario start from a clean connection.
            $this->databases()->purge($name);
        }

        $json = Recorder::encode($this->withDatabase($cassette, $this->databases()->connection($name), $queries));

        foreach ($tokens as $token) {
            if (str_contains($json, Str::after($token, '|'))) {
                $this->components->error('Not written: a response contains the token issued for recording, and a token must never be written to a cassette.');

                return false;
            }
        }

        foreach ($cassette['steps'] as $step) {
            $status = $step['response']['status'];
            $color = $status >= 500 ? 'red' : ($status >= 400 ? 'yellow' : 'green');

            $this->components->twoColumnDetail(
                "  {$step['id']} <fg=gray>{$step['request']['method']} {$step['request']['path']}</>",
                "<fg={$color}>{$status}</>",
            );
        }

        file_put_contents("{$output}/{$scenario['scenario']}.json", $json);

        return true;
    }

    /**
     * The users named by a token placeholder in the scenario's headers or its steps' headers.
     *
     * @param  Scenario  $scenario
     * @return list<string>
     */
    private function placeholders(array $scenario): array
    {
        $values = array_values($scenario['headers']);

        foreach ($scenario['steps'] as $step) {
            array_push($values, ...array_values($step['request']['headers']));
        }

        preg_match_all(self::TOKEN_PLACEHOLDER, implode("\n", array_filter($values, is_string(...))), $matches);

        return array_values(array_unique($matches[1]));
    }

    /**
     * Finds a user with the default guard's user provider: by email when the value has an `@`, by id otherwise.
     *
     * @throws InvalidArgumentException When there is no such user.
     */
    private function user(string $user): Authenticatable
    {
        $guard = config('auth.defaults.guard');
        $provider = is_string($guard) ? config("auth.guards.{$guard}.provider") : null;
        $users = $this->laravel->make(AuthManager::class)->createUserProvider(is_string($provider) ? $provider : null);

        $found = str_contains($user, '@')
            ? $users?->retrieveByCredentials(['email' => $user])
            : $users?->retrieveById($user);

        return $found ?? throw new InvalidArgumentException(
            "No user [{$user}] in the default guard's user provider. Pass an id or an email that exists in the database being read."
        );
    }

    /**
     * Issues a Sanctum personal access token for the user. It is created inside the scenario's transaction, so the
     * rollback deletes it.
     *
     * @throws InvalidArgumentException When the user model cannot issue Sanctum tokens.
     */
    private function token(string $user): string
    {
        $model = $this->user($user);
        $token = method_exists($model, 'createToken') ? $model->createToken('restify:record') : null;

        if (! $token instanceof NewAccessToken) {
            throw new InvalidArgumentException('Recording as a user needs Laravel Sanctum: the user model must use Laravel\Sanctum\HasApiTokens.');
        }

        return $token->plainTextToken;
    }

    /**
     * The HTTP kernel of a new application that shares the recording's database connection, so the step sees the
     * scenario's transaction. Mail, notifications and queued jobs are faked, and outgoing HTTP requests are refused. The
     * scenario's `config` values are set.
     *
     * Debug mode is off, as in production: with `APP_DEBUG=true`, an error answers with a stack trace, which no other
     * application can answer the same way.
     *
     * @param  array<string, mixed>  $config
     */
    private function freshKernel(string $name, Connection $connection, array $config): Kernel
    {
        $app = (self::$createApplication ?? $this->createApplication(...))();
        $app->make('config')->set([...$config, 'app.debug' => false]);

        $databases = $app->make(DatabaseManager::class);
        $databases->purge($name);
        $databases->extend($name, fn (): Connection => $connection);

        Mail::fake();
        Notification::fake();
        Queue::fake();
        Http::preventStrayRequests();

        return $app->make(Kernel::class);
    }

    /**
     * A new application from `bootstrap/app.php`, bootstrapped for HTTP.
     */
    private function createApplication(): Application
    {
        $app = require $this->laravel->bootstrapPath('app.php');

        if (! $app instanceof Application) {
            throw new InvalidArgumentException('bootstrap/app.php must return the application. Use RecordCommand::createApplicationUsing() to build it another way.');
        }

        $app->make(Kernel::class)->bootstrap();

        return $app;
    }

    /**
     * Points the container, the facades and Eloquent back at this command's application, after each step's
     * application took them over.
     */
    private function restoreApplication(): void
    {
        Container::setInstance($this->laravel);
        Facade::setFacadeApplication($this->laravel);
        Facade::clearResolvedInstances();
        Model::setConnectionResolver($this->databases());
        Model::setEventDispatcher($this->laravel->make(Dispatcher::class));
    }

    /**
     * Adds what the replay needs to check that it runs on a copy of the same database: the driver and, for each
     * table the scenario's queries named, its columns and its number of rows after the rollback.
     *
     * @param  Cassette  $cassette
     * @param  array<mixed>  $queries
     * @return array<string, mixed>
     */
    private function withDatabase(array $cassette, Connection $connection, array $queries): array
    {
        $schema = $connection->getSchemaBuilder();
        preg_match_all('/[A-Za-z_][A-Za-z0-9_]*/', implode(' ', array_filter($queries, is_string(...))), $words);

        $tables = [];
        foreach (array_intersect($schema->getTableListing(schemaQualified: false), $words[0]) as $table) {
            $table = Str::after($table, $connection->getTablePrefix());
            $columns = $schema->getColumnListing($table);
            sort($columns);

            $tables[$table] = ['columns' => $columns, 'rows' => $connection->table($table)->count()];
        }
        ksort($tables);

        $steps = $cassette['steps'];
        unset($cassette['steps']);

        return $cassette + [
            'database' => ['driver' => $connection->getDriverName(), 'tables' => $tables],
            'steps' => $steps,
        ];
    }

    private function databases(): DatabaseManager
    {
        return $this->laravel->make(DatabaseManager::class);
    }

    private function stringOption(string $name): ?string
    {
        $value = $this->option($name);

        return is_string($value) && $value !== '' ? $value : null;
    }

    private function absolute(string $path): string
    {
        return preg_match('#^([/\\\\]|[A-Za-z]:)#', $path) ? $path : $this->laravel->basePath($path);
    }
}
