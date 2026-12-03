<?php

namespace BinarCode\RestifyRustMigrate\Tests\Oracle;

use PHPUnit\Framework\Attributes\RunTestsInSeparateProcesses;

/**
 * Exports the oracle's blog (tests/Oracle/App) with `restify:export` and compares the manifest with the committed
 * snapshot, tests/Oracle/manifest.snapshot.json.
 *
 * With RESTIFY_ORACLE_RECORD=1 it writes the snapshot. Without it, it fails when the export no longer gives the
 * snapshot, so a change to the manifest cannot go unnoticed. The application is the one RecordCassettesTest records,
 * so the manifest describes exactly the app behind the cassettes.
 */
#[RunTestsInSeparateProcesses]
class ExportManifestTest extends OracleTestCase
{
    private const SNAPSHOT = __DIR__.'/manifest.snapshot.json';

    private string $output;

    protected function setUp(): void
    {
        $this->output = (string) tempnam(sys_get_temp_dir(), 'restify-manifest-');

        parent::setUp();

        $this->migrate();
    }

    protected function tearDown(): void
    {
        parent::tearDown();

        @unlink($this->output);
    }

    public function test_the_manifest_is_the_snapshot(): void
    {
        $this->artisan('restify:export', [
            '--output' => $this->output,
            '--root' => dirname(__DIR__, 2),
            '--pretty' => true,
        ])->assertSuccessful();

        $manifest = (string) file_get_contents($this->output);

        if (getenv('RESTIFY_ORACLE_RECORD')) {
            file_put_contents(self::SNAPSHOT, $manifest);
            $this->addToAssertionCount(1);

            return;
        }

        $this->assertFileExists(self::SNAPSHOT, 'Record the snapshot: RESTIFY_ORACLE_RECORD=1 vendor/bin/phpunit --filter ExportManifestTest');

        $this->assertSame(
            $this->comparable((string) file_get_contents(self::SNAPSHOT)),
            $this->comparable($manifest),
            'restify:export no longer gives manifest.snapshot.json. If the change is intended, record again: '
            .'RESTIFY_ORACLE_RECORD=1 vendor/bin/phpunit --filter ExportManifestTest',
        );
    }

    /**
     * The manifest without what may differ between two machines: the PHP, Laravel and Restify versions.
     */
    private function comparable(string $json): string
    {
        $manifest = json_decode($json, true, flags: JSON_THROW_ON_ERROR);
        unset($manifest['app']['versions']);

        return json_encode($manifest, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION);
    }
}
