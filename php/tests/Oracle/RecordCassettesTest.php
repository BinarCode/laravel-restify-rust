<?php

namespace BinarCode\RestifyRustMigrate\Tests\Oracle;

use BinarCode\RestifyRustMigrate\Oracle\Recorder;
use Closure;
use Illuminate\Contracts\Http\Kernel;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\Attributes\RunTestsInSeparateProcesses;

/**
 * Records what Restify answers to each scenario in oracle/scenarios, the contract Restify for Rust replays.
 *
 * With RESTIFY_ORACLE_RECORD=1 it writes the cassettes to oracle/cassettes. Without it, it fails when a
 * committed cassette is no longer what Restify answers, so a change to the contract cannot go unnoticed.
 *
 * The fixture is the small blog of OracleTestCase. Each scenario runs in its own process on its own SQLite file,
 * and each step gets a fresh application (see Recorder).
 */
#[RunTestsInSeparateProcesses]
class RecordCassettesTest extends OracleTestCase
{
    /**
     * @return iterable<string, array{string}>
     */
    public static function scenarios(): iterable
    {
        foreach (glob(self::ORACLE.'/scenarios/*.json') as $file) {
            yield basename($file, '.json') => [basename($file, '.json')];
        }
    }

    #[DataProvider('scenarios')]
    public function test_the_cassette_is_what_restify_answers(string $name): void
    {
        $scenario = Recorder::scenario(file_get_contents(self::ORACLE."/scenarios/{$name}.json"), self::ORACLE.'/scenarios');

        $this->migrateAndSeed($scenario['seed'] ?? 'blog');

        $cassette = (new Recorder(function () use ($scenario): Kernel {
            $this->refreshApplication();
            config($scenario['config'] ?? []);

            return $this->app->make(Kernel::class);
        }))->record($scenario);

        $file = self::ORACLE."/cassettes/{$name}.json";

        if (getenv('RESTIFY_ORACLE_RECORD')) {
            file_put_contents($file, Recorder::encode($cassette));
            $this->addToAssertionCount(1);

            return;
        }

        $this->assertFileExists($file, "Record the cassette: RESTIFY_ORACLE_RECORD=1 vendor/bin/phpunit --filter {$name}");

        $this->assertSame(
            $this->comparable(json_decode(file_get_contents($file))),
            $this->comparable(json_decode(Recorder::encode($cassette))),
            "Restify no longer answers what cassettes/{$name}.json says. If the change is intended, record again: "
            .'RESTIFY_ORACLE_RECORD=1 vendor/bin/phpunit php/tests/Oracle',
        );
    }

    /**
     * The cassette as JSON without what is allowed to change between two recordings: the versions it was recorded
     * with, the value of every volatile pointer, which only has to keep its JSON type, and the random file names at
     * every hashed pointer, which only have to keep their shape.
     */
    private function comparable(object $cassette): string
    {
        unset($cassette->recorded);

        foreach ($cassette->steps as $step) {
            foreach ($step->volatile as $pointer) {
                $step->response->body = $this->replaceAt($step->response->body, $pointer, fn (mixed $value): string => 'volatile '.get_debug_type($value));
            }
            foreach ($step->hashed ?? [] as $pointer) {
                $step->response->body = $this->replaceAt($step->response->body, $pointer, fn (mixed $value): mixed => is_string($value) ? Recorder::withoutHashedNames($value) : $value);
            }
        }

        return json_encode($cassette, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION);
    }

    /**
     * Replaces the value at a JSON pointer (RFC 6901) with what `$replace` makes of it.
     *
     * @param  Closure(mixed): mixed  $replace
     */
    private function replaceAt(mixed $value, string $pointer, Closure $replace): mixed
    {
        if ($pointer === '') {
            return $replace($value);
        }

        $tokens = explode('/', substr($pointer, 1));
        $key = str_replace(['~1', '~0'], ['/', '~'], array_shift($tokens));
        $rest = $tokens === [] ? '' : '/'.implode('/', $tokens);

        if (is_object($value) && property_exists($value, $key)) {
            $value->{$key} = $this->replaceAt($value->{$key}, $rest, $replace);
        } elseif (is_array($value) && array_key_exists((int) $key, $value)) {
            $value[(int) $key] = $this->replaceAt($value[(int) $key], $rest, $replace);
        } else {
            $this->fail("The pointer part [{$key}] is not in the response body: ".json_encode($value));
        }

        return $value;
    }
}
