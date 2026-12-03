<?php

namespace BinarCode\RestifyRustMigrate\Commands;

use Illuminate\Console\Command;
use Illuminate\Support\Facades\File;
use RuntimeException;

/**
 * Writes the `restify-migrate` skill into this application, so that an AI coding agent working
 * here can run the whole migration to Restify for Rust, from the export on.
 *
 * The skill's files are not kept in this package's code: they are read from
 * `restify/skills/restify-migrate` of the package, the same folder the Rust crate ships.
 */
class RustInstallCommand extends Command
{
    /** The skill's name: its folder, and the slash command in Claude Code. */
    public const SKILL = 'restify-migrate';

    /**
     * Where the skill goes. `.agents/skills` is the folder agents share. Claude Code reads skills
     * only from `.claude/skills`, and only skills there are slash commands, such as `/restify-migrate`.
     */
    public const DIRECTORIES = ['.agents/skills', '.claude/skills'];

    /** The skill's line in `AGENTS.md`, in the form `restify:install` uses on the Rust side. */
    public const AGENTS_LINE = '- `restify-migrate` — Moving this Restify for Laravel (PHP) application to Restify for Laravel for Rust, proven by replaying what PHP answered.';

    protected $signature = 'restify:rust-install
        {--path= : The application folder to write the skill into (default: the base path)}';

    protected $description = 'Install the restify-migrate skill for AI coding agents, which moves this application to Restify for Rust';

    public function handle(): int
    {
        $base = rtrim($this->stringOption('path') ?? base_path(), '/');
        $source = self::skillSource();

        foreach (self::DIRECTORIES as $directory) {
            $target = $base.'/'.$directory.'/'.self::SKILL;

            foreach (self::skillFiles() as $file) {
                File::ensureDirectoryExists(dirname($target.'/'.$file));
                File::copy($source.'/'.$file, $target.'/'.$file);

                if (str_starts_with($file, 'scripts/')) {
                    chmod($target.'/'.$file, 0755);
                }
            }

            $this->info("Wrote {$directory}/".self::SKILL.'.');
        }

        $this->listInAgentsFile($base.'/AGENTS.md');

        $this->newLine();
        $this->line('Next, tell your AI coding agent: "migrate this application to Rust with the restify-migrate skill".');
        $this->line('In Claude Code, you can type /restify-migrate instead.');

        return self::SUCCESS;
    }

    /** The skill's folder inside this package. */
    public static function skillSource(): string
    {
        $source = dirname(__DIR__, 3).'/restify/skills/'.self::SKILL;

        if (! is_file($source.'/SKILL.md')) {
            throw new RuntimeException("The skill is missing from this package: {$source}/SKILL.md. Install the package again with `composer reinstall binarcode/laravel-restify-rust-migrate`.");
        }

        return $source;
    }

    /**
     * The skill's files, relative to its folder, such as `SKILL.md` and `scripts/docs-path.sh`.
     *
     * @return list<string>
     */
    public static function skillFiles(): array
    {
        $source = self::skillSource();

        $files = array_map(
            fn (\SplFileInfo $file): string => ltrim(substr($file->getPathname(), strlen($source)), '/'),
            File::allFiles($source),
        );
        sort($files);

        return $files;
    }

    /**
     * Adds the skill's line to `AGENTS.md` when that file exists and doesn't name the skill yet:
     * after the last line of its skills list, or under a new `## Skills` heading. The rest of the
     * file stays as it is. Without `AGENTS.md`, nothing is created.
     */
    private function listInAgentsFile(string $path): void
    {
        if (! is_file($path)) {
            $this->line('No AGENTS.md found, so the skill isn\'t listed anywhere. Agents still find it in .agents/skills.');

            return;
        }

        $contents = (string) file_get_contents($path);

        if (str_contains($contents, self::SKILL)) {
            return;
        }

        file_put_contents($path, self::withSkillLine($contents, self::AGENTS_LINE));
        $this->info('Listed '.self::SKILL.' in AGENTS.md.');
    }

    /**
     * The contents of an `AGENTS.md` with a skill's line added: at the end of its skills list when
     * it has one, and under a new `## Skills` heading otherwise. The same rule as `restify:install`.
     */
    public static function withSkillLine(string $contents, string $line): string
    {
        $lines = preg_split('/\r?\n/', rtrim($contents, "\r\n")) ?: [];
        $lastSkill = null;

        foreach ($lines as $index => $existing) {
            if (str_starts_with($existing, '- `') && str_contains($existing, '` — ')) {
                $lastSkill = $index;
            }
        }

        if ($lastSkill === null) {
            return rtrim($contents)."\n\n## Skills\n\n{$line}\n";
        }

        array_splice($lines, $lastSkill + 1, 0, [$line]);

        return implode("\n", $lines)."\n";
    }

    private function stringOption(string $name): ?string
    {
        $value = $this->option($name);

        return is_string($value) && $value !== '' ? $value : null;
    }
}
