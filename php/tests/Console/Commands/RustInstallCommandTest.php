<?php

namespace BinarCode\RestifyRustMigrate\Tests\Console\Commands;

use BinarCode\RestifyRustMigrate\Commands\RustInstallCommand;
use BinarCode\RestifyRustMigrate\RestifyRustMigrateServiceProvider;
use Illuminate\Support\Facades\File;
use Illuminate\Testing\PendingCommand;
use Orchestra\Testbench\TestCase;
use PHPUnit\Framework\Attributes\Test;

class RustInstallCommandTest extends TestCase
{
    /** The skill in the repository: the one folder its text is kept in. */
    private const SKILL = __DIR__.'/../../../../restify/skills/restify-migrate';

    private string $folder;

    protected function getPackageProviders($app): array
    {
        return [RestifyRustMigrateServiceProvider::class];
    }

    protected function setUp(): void
    {
        parent::setUp();

        $this->folder = sys_get_temp_dir().'/restify-rust-install-'.bin2hex(random_bytes(8));
        File::ensureDirectoryExists($this->folder);
    }

    protected function tearDown(): void
    {
        File::deleteDirectory($this->folder);

        parent::tearDown();
    }

    #[Test]
    public function it_reads_the_skill_from_the_folder_the_crate_ships(): void
    {
        $this->assertSame(realpath(self::SKILL), realpath(RustInstallCommand::skillSource()));
        $this->assertSame(['SKILL.md', 'scripts/docs-path.sh'], RustInstallCommand::skillFiles());
    }

    #[Test]
    public function it_writes_the_skill_for_every_agent_and_for_claude_code(): void
    {
        $this->install()
            ->expectsOutputToContain('Wrote .agents/skills/restify-migrate.')
            ->expectsOutputToContain('Wrote .claude/skills/restify-migrate.')
            ->expectsOutputToContain('migrate this application to Rust with the restify-migrate skill')
            ->expectsOutputToContain('/restify-migrate')
            ->assertSuccessful();

        foreach (['.agents/skills', '.claude/skills'] as $directory) {
            $skill = "{$this->folder}/{$directory}/restify-migrate";

            $this->assertFileEquals(self::SKILL.'/SKILL.md', "{$skill}/SKILL.md");
            $this->assertFileEquals(self::SKILL.'/scripts/docs-path.sh', "{$skill}/scripts/docs-path.sh");
            $this->assertStringStartsWith("---\nname: restify-migrate\ndescription: ", (string) file_get_contents("{$skill}/SKILL.md"));
            $this->assertTrue(is_executable("{$skill}/scripts/docs-path.sh"));
        }
    }

    #[Test]
    public function installing_again_rewrites_its_files_and_touches_nothing_else(): void
    {
        File::ensureDirectoryExists("{$this->folder}/.claude/skills/restify-migrate");
        File::put("{$this->folder}/.claude/skills/restify-migrate/SKILL.md", 'an old version');
        File::ensureDirectoryExists("{$this->folder}/.claude/skills/other");
        File::put("{$this->folder}/.claude/skills/other/SKILL.md", 'another skill');
        File::put("{$this->folder}/.claude/settings.json", '{}');

        $this->install()->assertSuccessful();
        $first = $this->snapshot();
        $this->install()->assertSuccessful();

        $this->assertSame($first, $this->snapshot());
        $this->assertFileEquals(self::SKILL.'/SKILL.md', "{$this->folder}/.claude/skills/restify-migrate/SKILL.md");
        $this->assertSame('another skill', file_get_contents("{$this->folder}/.claude/skills/other/SKILL.md"));
        $this->assertSame('{}', file_get_contents("{$this->folder}/.claude/settings.json"));
        $this->assertFileDoesNotExist("{$this->folder}/AGENTS.md");
        $this->assertFileDoesNotExist("{$this->folder}/CLAUDE.md");
    }

    #[Test]
    public function it_lists_the_skill_at_the_end_of_the_skills_in_agents_md(): void
    {
        File::put("{$this->folder}/AGENTS.md", "# App\n\n## Skills\n\n- `pest-testing` — Tests.\n\n## Rules\n\nBe kind.\n");

        $this->install()->expectsOutputToContain('Listed restify-migrate in AGENTS.md.')->assertSuccessful();
        $this->install()->assertSuccessful();

        $this->assertSame(
            "# App\n\n## Skills\n\n- `pest-testing` — Tests.\n".RustInstallCommand::AGENTS_LINE."\n\n## Rules\n\nBe kind.\n",
            file_get_contents("{$this->folder}/AGENTS.md"),
        );
    }

    #[Test]
    public function it_adds_a_skills_heading_to_an_agents_md_without_one(): void
    {
        File::put("{$this->folder}/AGENTS.md", "<laravel-boost-guidelines>\n# Laravel Application\n</laravel-boost-guidelines>\n");

        $this->install()->assertSuccessful();

        $this->assertSame(
            "<laravel-boost-guidelines>\n# Laravel Application\n</laravel-boost-guidelines>\n\n## Skills\n\n".RustInstallCommand::AGENTS_LINE."\n",
            file_get_contents("{$this->folder}/AGENTS.md"),
        );
        $this->assertFileDoesNotExist("{$this->folder}/CLAUDE.md");
    }

    private function install(): PendingCommand
    {
        $command = $this->artisan('restify:rust-install', ['--path' => $this->folder]);
        assert($command instanceof PendingCommand);

        return $command;
    }

    /**
     * Every file under the application folder, with its contents.
     *
     * @return array<string, string>
     */
    private function snapshot(): array
    {
        $files = [];
        foreach (File::allFiles($this->folder, true) as $file) {
            $files[$file->getRelativePathname()] = $file->getContents();
        }
        ksort($files);

        return $files;
    }
}
