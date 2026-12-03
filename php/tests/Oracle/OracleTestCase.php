<?php

namespace BinarCode\RestifyRustMigrate\Tests\Oracle;

use BinarCode\RestifyRustMigrate\RestifyRustMigrateServiceProvider;
use Binaryk\LaravelRestify\Http\Middleware\AuthorizeRestify;
use Binaryk\LaravelRestify\Http\Middleware\DispatchRestifyStartingEvent;
use Binaryk\LaravelRestify\LaravelRestifyServiceProvider;
use Binaryk\LaravelRestify\MCP\RestifyServer;
use Binaryk\LaravelRestify\Tests\Oracle\App\Http\Middleware\UseMcpMode;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;
use Binaryk\LaravelRestify\Tests\Oracle\App\Providers\RestifyServiceProvider;
use Illuminate\Filesystem\Filesystem;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;
use Laravel\Mcp\Facades\Mcp;
use Laravel\Mcp\Server\McpServiceProvider;
use Laravel\Sanctum\SanctumServiceProvider;
use Orchestra\Testbench\TestCase;

/**
 * The oracle's blog app in tests/Oracle/App: real Sanctum tokens, the default Restify config with `auth:sanctum`
 * turned on as the authentication guide says, and debug off.
 *
 * Each test gets its own SQLite file, so the applications created during a test (one per recorded step) share the
 * data.
 */
abstract class OracleTestCase extends TestCase
{
    protected const ORACLE = __DIR__.'/../../../oracle';

    protected string $database;

    /** The `public` disk's folder, where file fields store uploads. Each test gets an empty one. */
    protected string $disk;

    protected function setUp(): void
    {
        $this->database = tempnam(sys_get_temp_dir(), 'restify-oracle-');
        $this->disk = sys_get_temp_dir().'/restify-oracle-disk-'.bin2hex(random_bytes(8));

        parent::setUp();
    }

    protected function tearDown(): void
    {
        parent::tearDown();

        @unlink($this->database);
        (new Filesystem)->deleteDirectory($this->disk);
    }

    protected function getPackageProviders($app): array
    {
        return [
            LaravelRestifyServiceProvider::class,
            RestifyRustMigrateServiceProvider::class,
            SanctumServiceProvider::class,
            McpServiceProvider::class,
            RestifyServiceProvider::class,
        ];
    }

    protected function defineEnvironment($app): void
    {
        $app['config']->set([
            'app.debug' => false,
            // Fixed, so the signed verification links are the same on every recording. Restify for Rust's oracle tests
            // sign with the same key, so a link PHP mailed must work there too.
            'app.key' => 'base64:la8jDWcqBHfGO6PR+OA9FAZqdi0XQKuhnzqc5tUATZs=',
            // Mail is kept in memory and nothing is sent: the recorder reads what each step mailed (see Recorder).
            'mail.default' => 'array',
            'queue.default' => 'sync',
            // The auth rate limiters use the cache: keep it in memory however the suite is started.
            'cache.default' => 'array',
            'database.default' => 'oracle',
            'database.connections.oracle' => [
                'driver' => 'sqlite',
                'database' => $this->database,
                'prefix' => '',
                'foreign_key_constraints' => true,
            ],
            // The disk File and Image fields store on by default, in a temporary folder.
            'filesystems.disks.public' => [
                'driver' => 'local',
                'root' => $this->disk,
                'url' => 'http://localhost/storage',
                'visibility' => 'public',
                'throw' => false,
            ],
            'restify.auth.user_model' => User::class,
            'restify.middleware' => [
                'api',
                'auth:sanctum',
                DispatchRestifyStartingEvent::class,
                AuthorizeRestify::class,
            ],
        ]);
    }

    protected function defineRoutes($router): void
    {
        Route::prefix('api')->group(function () {
            Route::restifyAuth();
        });

        // The MCP server, as the MCP guide registers it, once per mode: UseMcpMode sets the mode, which a real
        // application reads from its config.
        Mcp::web('mcp/restify', RestifyServer::class)
            ->middleware(['auth:sanctum', UseMcpMode::class.':wrapper']);
        Mcp::web('mcp/restify-direct', RestifyServer::class)
            ->middleware(['auth:sanctum', UseMcpMode::class.':direct']);
        Mcp::web('mcp/restify-read-only', RestifyServer::class)
            ->middleware(['auth:sanctum', UseMcpMode::class.':direct,read-only']);
        Mcp::web('mcp/restify-wrapper-read-only', RestifyServer::class)
            ->middleware(['auth:sanctum', UseMcpMode::class.':wrapper,read-only']);
    }

    protected function migrate(): void
    {
        $this->artisan('migrate', [
            '--realpath' => true,
            '--path' => [
                __DIR__.'/database/migrations',
                dirname(__DIR__, 3).'/vendor/laravel/sanctum/database/migrations',
            ],
        ])->assertSuccessful();
    }

    protected function migrateAndSeed(string $seed): void
    {
        $this->migrate();

        (include dirname(__DIR__, 3).'/vendor/binaryk/laravel-restify/database/migrations/create_action_logs_table.php.stub')->up();

        foreach (json_decode(file_get_contents(self::ORACLE."/seeds/{$seed}.json"), true) as $table) {
            DB::table($table['table'])->insert($table['rows']);
        }
    }
}
