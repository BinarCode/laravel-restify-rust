<?php

namespace BinarCode\RestifyRustMigrate\Tests\Console\Commands;

use BinarCode\RestifyRustMigrate\Export\Manifest;
use BinarCode\RestifyRustMigrate\Tests\Fixtures\Export\ExportProbeRepository;
use BinarCode\RestifyRustMigrate\Tests\Oracle\OracleTestCase;
use Binaryk\LaravelRestify\Restify;
use PHPUnit\Framework\Attributes\Test;

class ExportCommandTest extends OracleTestCase
{
    private string $output;

    private string $root;

    protected function setUp(): void
    {
        parent::setUp();

        Restify::repositories([ExportProbeRepository::class]);

        $this->output = (string) tempnam(sys_get_temp_dir(), 'restify-manifest-');
        $this->root = dirname(__DIR__, 3);
    }

    protected function tearDown(): void
    {
        @unlink($this->output);

        parent::tearDown();
    }

    #[Test]
    public function it_describes_every_registered_repository(): void
    {
        $manifest = $this->export();

        $this->assertSame(Manifest::VERSION, $manifest['version']);
        $this->assertEqualsCanonicalizing(
            array_map(fn (string $class): string => $class::uriKey(), Restify::$repositories),
            array_column($manifest['repositories'], 'uri_key'),
        );
    }

    #[Test]
    public function it_quotes_closures_without_calling_them(): void
    {
        $probe = $this->probe($this->export());
        $title = $probe['fields'][$probe['views']['index'][0]];

        $this->assertSame('closure', $title['callbacks']['can_see']['kind']);
        $this->assertSame('closure', $title['default']['kind']);
        $this->assertSame('closure', $title['sortable']['using']['kind']);
        $this->assertSame('closure', $title['matchable']['using']['kind']);

        // hideFromIndex(fn) is stored as "shown when the closure says no": the user's closure, negated.
        $this->assertTrue($title['show_on_index']['negate']);
        $this->assertStringContainsString(
            'hideFromIndex ran',
            $this->code($title['show_on_index']['source']),
        );
    }

    #[Test]
    public function it_quotes_the_source_of_each_closure(): void
    {
        $manifest = $this->export();
        $title = $this->probe($manifest)['fields'][0];
        $span = $manifest['sources'][$title['callbacks']['can_see']['source']];

        $this->assertSame('tests/Fixtures/Export/ExportProbeRepository.php', $span['file']);
        $this->assertSame($span['start'], $span['end']);
        $this->assertStringContainsString("->canSee(fn () => throw new LogicException('canSee ran'))", $span['code']);
    }

    #[Test]
    public function it_reports_rules_and_plain_options_as_values(): void
    {
        $probe = $this->probe($this->export());
        [$title, $description] = array_map(fn (int $i): array => $probe['fields'][$i], $probe['views']['show']);

        $this->assertSame(
            ['required', ['kind' => 'object', 'class' => 'Illuminate\Validation\Rules\Unique', 'string' => 'unique:posts,title,NULL,id']],
            $title['rules']['store'],
        );
        $this->assertSame(['kind' => 'value', 'value' => 'What the post is about.'], $description['description']);
        $this->assertSame('closure', $description['readonly']['kind']);
        $this->assertSame('closure', $description['value']['kind']);
    }

    #[Test]
    public function a_field_list_that_cannot_be_built_is_an_issue_not_a_failure(): void
    {
        $manifest = $this->export();
        $probe = $this->probe($manifest);

        $this->assertNull($probe['views']['store']);
        $this->assertNotNull($probe['views']['update']);
        $this->assertContains(
            ['repository' => ExportProbeRepository::class, 'part' => 'views.store'],
            array_map(fn (array $issue): array => array_intersect_key($issue, ['repository' => 1, 'part' => 1]), $manifest['issues']),
        );
    }

    #[Test]
    public function it_redacts_secrets_and_holds_no_absolute_path(): void
    {
        config()->set('restify.restifyjs.token', 'a-real-secret');

        $this->export();
        $json = (string) file_get_contents($this->output);

        $this->assertStringNotContainsString('a-real-secret', $json);
        $this->assertStringContainsString('"token":"'.Manifest::REDACTED.'"', $json);
        $this->assertStringNotContainsString($this->root, $json);
        $this->assertStringNotContainsString(str_replace('/', '\/', $this->root), $json);
    }

    #[Test]
    public function two_exports_of_the_same_app_are_the_same(): void
    {
        $this->export();
        $first = file_get_contents($this->output);

        $this->export();

        $this->assertSame($first, file_get_contents($this->output));
    }

    /**
     * @return array<string, mixed>
     */
    private function export(): array
    {
        $this->artisan('restify:export', ['--output' => $this->output, '--root' => $this->root])->assertSuccessful();

        return json_decode((string) file_get_contents($this->output), true, flags: JSON_THROW_ON_ERROR);
    }

    /**
     * @param  array<string, mixed>  $manifest
     * @return array<string, mixed>
     */
    private function probe(array $manifest): array
    {
        foreach ($manifest['repositories'] as $repository) {
            if ($repository['class'] === ExportProbeRepository::class) {
                return $repository;
            }
        }

        $this->fail('The probe repository is not in the manifest.');
    }

    private function code(string $source): string
    {
        $manifest = json_decode((string) file_get_contents($this->output), true);

        return $manifest['sources'][$source]['code'];
    }
}
