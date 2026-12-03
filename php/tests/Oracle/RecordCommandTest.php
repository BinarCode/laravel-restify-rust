<?php

namespace BinarCode\RestifyRustMigrate\Tests\Oracle;

use BinarCode\RestifyRustMigrate\Commands\RecordCommand;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;
use Illuminate\Support\Facades\DB;
use PHPUnit\Framework\Attributes\RunTestsInSeparateProcesses;

/**
 * `php artisan restify:record` on the oracle's blog app.
 */
#[RunTestsInSeparateProcesses]
class RecordCommandTest extends OracleTestCase
{
    private string $directory;

    protected function setUp(): void
    {
        parent::setUp();

        $this->directory = sys_get_temp_dir().'/restify-record-'.uniqid();
        mkdir($this->directory);

        // Each step's application is a new Testbench application: this test case's environment, on the same SQLite file.
        RecordCommand::createApplicationUsing(fn () => $this->createApplication());

        $this->migrateAndSeed('blog');
    }

    protected function tearDown(): void
    {
        RecordCommand::createApplicationUsing(null);
        exec('rm -rf '.escapeshellarg($this->directory));

        parent::tearDown();
    }

    protected function defineEnvironment($app): void
    {
        parent::defineEnvironment($app);

        // `--as` finds users with the default guard's provider, as an application configures it.
        $app['config']->set('auth.providers.users.model', User::class);
    }

    public function test_generate_writes_one_read_only_scenario_per_repository(): void
    {
        $this->artisan('restify:record', ['--generate' => true, '--scenarios' => $this->directory, '--as' => ['ada@example.com']])
            ->assertSuccessful();

        $this->assertSame(
            ['articles.json', 'auth.json', 'bulletins.json', 'comments.json', 'documents.json', 'guest.json', 'labels.json', 'notes.json', 'posts.json', 'tags.json', 'teams.json', 'users.json'],
            array_map('basename', glob("{$this->directory}/*.json")),
        );

        $posts = json_decode(file_get_contents("{$this->directory}/posts.json"), true);

        $this->assertSame('posts', $posts['scenario']);
        $this->assertSame(['accept' => 'application/json', 'authorization' => 'Bearer {{token:ada@example.com}}'], $posts['headers']);
        $this->assertSame(['GET'], array_values(array_unique(array_map(fn ($step) => $step['request']['method'], $posts['steps']))));
        $this->assertSame([
            'list' => '/api/restify/posts',
            'per-page' => '/api/restify/posts?perPage=2',
            'page-2' => '/api/restify/posts?perPage=2&page=2',
            'sort-id-asc' => '/api/restify/posts?sort=id',
            'sort-id-desc' => '/api/restify/posts?sort=-id',
            'sort-title-asc' => '/api/restify/posts?sort=title',
            'sort-title-desc' => '/api/restify/posts?sort=-title',
            'sort-votes-asc' => '/api/restify/posts?sort=votes',
            'sort-votes-desc' => '/api/restify/posts?sort=-votes',
            'sort-published_at-asc' => '/api/restify/posts?sort=published_at',
            'sort-published_at-desc' => '/api/restify/posts?sort=-published_at',
            'sort-created_at-asc' => '/api/restify/posts?sort=created_at',
            'sort-created_at-desc' => '/api/restify/posts?sort=-created_at',
            'match-id' => '/api/restify/posts?id=1',
            'match-title' => '/api/restify/posts?title=Laravel%20for%20Rust',
            'match-user_id' => '/api/restify/posts?user_id=1',
            'match-votes' => '/api/restify/posts?votes=10',
            'match-featured' => '/api/restify/posts?featured=true',
            'match-rating' => '/api/restify/posts?rating=4.5%2C4.5',
            'match-published_at' => '/api/restify/posts?published_at=2026-01-02',
            'match-body' => '/api/restify/posts?body=A%20new%20framework%20for%20Rust%20developers.',
            'search' => '/api/restify/posts?search=Laravel',
            'related-user' => '/api/restify/posts?related=user',
            'related-comments' => '/api/restify/posts?related=comments',
            'related-tags' => '/api/restify/posts?related=tags',
            'show-1' => '/api/restify/posts/1',
            'show-2' => '/api/restify/posts/2',
            'show-3' => '/api/restify/posts/3',
            'actions' => '/api/restify/posts/actions',
            'getters' => '/api/restify/posts/getters',
            'actions-of-1' => '/api/restify/posts/1/actions',
            'getters-of-1' => '/api/restify/posts/1/getters',
            'getter-stats' => '/api/restify/posts/getters/stats',
            'getter-word-count-of-1' => '/api/restify/posts/1/getters/word-count',
        ], array_column(array_map(fn ($step) => ['id' => $step['id'], 'path' => $step['request']['path']], $posts['steps']), 'path', 'id'));
    }

    public function test_generate_writes_a_guest_scenario_and_an_auth_scenario(): void
    {
        // `auth` registers a user, so the command it says to run next records with --allow-writes.
        $this->artisan('restify:record', ['--generate' => true, '--scenarios' => $this->directory, '--as' => ['ada@example.com']])
            ->expectsOutputToContain("restify:record --scenarios={$this->directory} --allow-writes")
            ->assertSuccessful();

        $guest = json_decode(file_get_contents("{$this->directory}/guest.json"), true);
        $this->assertSame(['accept' => 'application/json', 'authorization' => null], $guest['headers']);
        $paths = array_column(array_map(fn ($step) => ['id' => $step['id'], 'path' => $step['request']['path']], $guest['steps']), 'path', 'id');
        $this->assertSame('/api/restify/posts', $paths['posts-list']);
        // `labels` is the only public repository, so it alone gets a show.
        $this->assertSame('/api/restify/labels/1', $paths['labels-show-1']);
        $this->assertSame([], array_filter(array_keys($paths), fn ($id) => str_contains($id, '-show-') && $id !== 'labels-show-1'));

        $auth = json_decode(file_get_contents("{$this->directory}/auth.json"), true);
        $this->assertSame(['accept' => 'application/json', 'authorization' => null], $auth['headers']);
        $this->assertSame(['login-missing', 'login-wrong-password', 'register-invalid', 'register'], array_column($auth['steps'], 'id'));
        $this->assertSame(['email' => 'ada@example.com', 'password' => 'not-the-password'], $auth['steps'][1]['request']['body']);
        $this->assertSame(['/meta/token'], $auth['steps'][3]['volatile']);

        // Recorded as written, the steps answer what a client would get, and the new user is rolled back.
        $users = User::query()->count();
        $this->artisan('restify:record', ['--scenarios' => "{$this->directory}/auth.json", '--output' => $this->directory, '--allow-writes' => true])
            ->assertSuccessful();
        $cassette = json_decode(file_get_contents("{$this->directory}/auth.json"), true);
        $this->assertSame([422, 401, 422, 200], array_map(fn ($step) => $step['response']['status'], $cassette['steps']));
        $this->assertSame($users, User::query()->count());
    }

    public function test_as_sends_a_scenario_file_without_a_user_as_that_user(): void
    {
        $scenario = fn (string $name, array $headers) => file_put_contents("{$this->directory}/{$name}.json", json_encode([
            'scenario' => $name,
            'headers' => $headers,
            'steps' => [['id' => 'list', 'request' => ['method' => 'GET', 'path' => '/api/restify/posts']]],
        ]));
        $scenario('anyone', ['accept' => 'application/json']);
        $scenario('guest', ['accept' => 'application/json', 'authorization' => null]);
        $output = "{$this->directory}/cassettes";

        $this->artisan('restify:record', ['--scenarios' => $this->directory, '--output' => $output, '--as' => ['ada@example.com']])
            ->assertSuccessful();

        $anyone = json_decode(file_get_contents("{$output}/anyone.json"), true)['steps'][0];
        $this->assertSame('Bearer {{token:ada@example.com}}', $anyone['request']['headers']['authorization']);
        $this->assertSame(200, $anyone['response']['status']);
        // The file names its own user, a guest, so `--as` leaves it alone.
        $guest = json_decode(file_get_contents("{$output}/guest.json"), true)['steps'][0];
        $this->assertArrayNotHasKey('authorization', $guest['request']['headers']);
        $this->assertSame(401, $guest['response']['status']);
    }

    public function test_an_error_is_recorded_without_debug_details(): void
    {
        // As a local `.env` has it: with debug on, an error page would carry a stack trace.
        config(['app.debug' => true]);
        RecordCommand::createApplicationUsing(function () {
            $app = $this->createApplication();
            $app['config']->set('app.debug', true);

            return $app;
        });
        file_put_contents("{$this->directory}/unknown.json", json_encode([
            'scenario' => 'unknown',
            'headers' => ['accept' => 'application/json', 'authorization' => 'Bearer {{token:ada@example.com}}'],
            'steps' => [['id' => 'unknown-repository', 'request' => ['method' => 'GET', 'path' => '/api/restify/widgets']]],
        ]));

        $this->artisan('restify:record', ['--scenarios' => "{$this->directory}/unknown.json", '--output' => $this->directory])
            ->assertSuccessful();

        $step = json_decode(file_get_contents("{$this->directory}/unknown.json"), true)['steps'][0];
        $this->assertSame(500, $step['response']['status']);
        $this->assertSame(['message' => 'Server Error'], $step['response']['body']);
    }

    public function test_generate_with_several_users_sends_each_step_as_each(): void
    {
        $this->artisan('restify:record', ['--generate' => true, '--scenarios' => $this->directory, '--as' => ['1', 'cleo@example.com']])
            ->assertSuccessful();

        $tags = json_decode(file_get_contents("{$this->directory}/tags.json"), true);

        $this->assertArrayNotHasKey('authorization', $tags['headers']);
        $this->assertSame('as-1-list', $tags['steps'][0]['id']);
        $this->assertSame(['authorization' => 'Bearer {{token:1}}'], $tags['steps'][0]['request']['headers']);
        $this->assertSame(['authorization' => 'Bearer {{token:cleo@example.com}}'], end($tags['steps'])['request']['headers']);
        $this->assertCount(count($tags['steps']) / 2, array_filter($tags['steps'], fn ($step) => str_starts_with($step['id'], 'as-cleo@example.com-')));
    }

    public function test_generate_refuses_a_user_that_does_not_exist(): void
    {
        $this->artisan('restify:record', ['--generate' => true, '--scenarios' => $this->directory, '--as' => ['nobody@example.com']])
            ->expectsOutputToContain('No user [nobody@example.com]')
            ->assertFailed();

        $this->assertSame([], glob("{$this->directory}/*.json"));
    }

    public function test_recording_as_a_user_writes_cassettes_without_the_token(): void
    {
        $tokens = DB::table('personal_access_tokens')->count();

        $this->artisan('restify:record', ['--output' => $this->directory, '--as' => ['ada@example.com']])
            ->expectsOutputToContain('Reading the database connection [oracle] (sqlite')
            ->assertSuccessful();

        $this->assertSame($tokens, DB::table('personal_access_tokens')->count(), 'The recording token is rolled back.');

        foreach (['comments', 'posts', 'tags', 'users'] as $name) {
            $json = file_get_contents("{$this->directory}/{$name}.json");
            $cassette = json_decode($json, true);

            $this->assertSame(1, $cassette['version']);
            $this->assertSame($name, $cassette['scenario']);
            $this->assertNull($cassette['seed']);
            $this->assertSame(['version', 'scenario', 'seed', 'now', 'recorded', 'database', 'steps'], array_keys($cassette));
            $this->assertSame('sqlite', $cassette['database']['driver']);
            $this->assertArrayHasKey($name, $cassette['database']['tables']);

            foreach ($cassette['steps'] as $step) {
                $this->assertSame(['id', 'request', 'response', 'volatile'], array_keys($step));
                $this->assertSame(['method', 'path', 'headers', 'body'], array_keys($step['request']));
                $this->assertSame(['status', 'headers', 'body'], array_keys($step['response']));
                $this->assertSame('Bearer {{token:ada@example.com}}', $step['request']['headers']['authorization']);
                $this->assertNotSame(401, $step['response']['status'], "{$name}: {$step['id']} was not authenticated.");
            }

            $this->assertDoesNotMatchRegularExpression('/"Bearer \d+\|/', $json);
        }

        $posts = json_decode(file_get_contents("{$this->directory}/posts.json"), true);
        $this->assertSame(
            ['columns' => ['body', 'created_at', 'deleted_at', 'featured', 'id', 'internal_notes', 'published_at', 'rating', 'title', 'updated_at', 'user_id', 'votes'], 'rows' => 8],
            $posts['database']['tables']['posts'],
        );
        $this->assertSame(4, $posts['database']['tables']['personal_access_tokens']['rows']);

        $list = $posts['steps'][0];
        $this->assertSame([200, 'lowercase rust notes'], [$list['response']['status'], $list['response']['body']['data'][0]['attributes']['title']]);
    }

    public function test_a_recording_answers_what_the_committed_cassette_says(): void
    {
        // The committed cassettes were recorded by RecordCassettesTest; the command must answer the same, writes
        // included, through its shared transaction and its own fresh application per step.
        foreach (['getters', 'writes', 'sanctum'] as $name) {
            $this->assertRecordsTheCommittedCassette($name);
        }
    }

    public function test_a_recording_has_the_links_the_steps_mailed(): void
    {
        // The command fakes notifications, so the links come from Laravel's notification fake, and the scenario's
        // `config` is set in each step's application. The `passwords` scenario starts from the `accounts` seed, which is
        // the `blog` seed's users and tokens plus reset tokens.
        $accounts = json_decode(file_get_contents(self::ORACLE.'/seeds/accounts.json'), true);
        foreach ($accounts as $table) {
            if ($table['table'] === 'password_reset_tokens') {
                DB::table($table['table'])->insert($table['rows']);
            }
        }

        $this->assertRecordsTheCommittedCassette('passwords');
    }

    private function assertRecordsTheCommittedCassette(string $name): void
    {
        $this->artisan('restify:record', [
            '--scenarios' => self::ORACLE."/scenarios/{$name}.json",
            '--output' => $this->directory,
            '--allow-writes' => true,
        ])->assertSuccessful();

        $committed = json_decode(file_get_contents(self::ORACLE."/cassettes/{$name}.json"), true);
        $recorded = json_decode(file_get_contents("{$this->directory}/{$name}.json"), true);

        foreach ($committed['steps'] as $index => $step) {
            foreach ($step['volatile'] as $pointer) {
                $this->assertSame(
                    gettype($this->at($step['response']['body'], $pointer)),
                    gettype($this->at($recorded['steps'][$index]['response']['body'], $pointer)),
                );
                $step['response']['body'] = $this->without($step['response']['body'], $pointer);
                $recorded['steps'][$index]['response']['body'] = $this->without($recorded['steps'][$index]['response']['body'], $pointer);
            }

            $this->assertEquals($step, $recorded['steps'][$index], "{$name}: {$step['id']}");
        }
    }

    public function test_writes_are_rolled_back(): void
    {
        $before = $this->dump();

        $this->artisan('restify:record', [
            '--scenarios' => self::ORACLE.'/scenarios/writes.json',
            '--output' => $this->directory,
            '--allow-writes' => true,
        ])->assertSuccessful();

        $cassette = json_decode(file_get_contents("{$this->directory}/writes.json"), true);
        $this->assertSame([201, 200], [$cassette['steps'][0]['response']['status'], $cassette['steps'][1]['response']['status']]);
        $this->assertSame($before, $this->dump());
    }

    public function test_a_scenario_with_writes_needs_allow_writes(): void
    {
        $this->artisan('restify:record', [
            '--scenarios' => self::ORACLE.'/scenarios/writes.json',
            '--output' => $this->directory,
        ])
            ->expectsOutputToContain('Pass --allow-writes')
            ->assertFailed();

        $this->assertFileDoesNotExist("{$this->directory}/writes.json");
    }

    public function test_it_asks_before_running_in_production(): void
    {
        $this->app['env'] = 'production';

        $this->artisan('restify:record', ['--output' => $this->directory, '--as' => ['1']])
            ->expectsConfirmation('Are you sure you want to run this command?', 'no')
            ->assertFailed();

        $this->assertSame([], glob("{$this->directory}/*.json"));
    }

    public function test_force_runs_in_production(): void
    {
        $this->app['env'] = 'production';

        $this->artisan('restify:record', ['--output' => $this->directory, '--as' => ['1'], '--force' => true])
            ->assertSuccessful();

        $this->assertFileExists("{$this->directory}/posts.json");
    }

    /**
     * Every row of every table, to compare the database before and after.
     *
     * @return array<string, list<array<string, mixed>>>
     */
    private function dump(): array
    {
        $tables = [];

        foreach (DB::connection()->getSchemaBuilder()->getTableListing(schemaQualified: false) as $table) {
            $tables[$table] = DB::table($table)->get()->map(fn ($row) => (array) $row)->all();
        }

        return $tables;
    }

    private function at(mixed $value, string $pointer): mixed
    {
        foreach (explode('/', substr($pointer, 1)) as $key) {
            $value = $value[$key];
        }

        return $value;
    }

    private function without(mixed $value, string $pointer): mixed
    {
        $keys = explode('/', substr($pointer, 1));
        $last = array_pop($keys);
        $target = &$value;

        foreach ($keys as $key) {
            $target = &$target[$key];
        }

        unset($target[$last]);

        return $value;
    }
}
