<?php

namespace BinarCode\RestifyRustMigrate\Commands;

use BinarCode\RestifyRustMigrate\Export\Manifest;
use Illuminate\Console\Command;
use Illuminate\Support\Facades\File;

/**
 * Writes `restify-manifest.json`, the description of this application that Restify for Rust imports.
 */
class ExportCommand extends Command
{
    protected $signature = 'restify:export
        {--output= : Where to write the manifest (default: restify-manifest.json in the base path)}
        {--root= : The folder that paths in the manifest are relative to (default: the base path)}
        {--pretty : Indent the JSON}';

    protected $description = 'Export the repositories, fields, models and routes as restify-manifest.json, for the migration to Restify for Rust';

    public function handle(): int
    {
        $output = $this->path('output', base_path('restify-manifest.json'));
        $exporter = new Manifest($this->path('root', base_path()));
        $manifest = $exporter->build();

        File::ensureDirectoryExists(dirname($output));
        File::put($output, Manifest::encode($manifest, (bool) $this->option('pretty')));

        $this->info(sprintf(
            'Wrote %s: %d repositories, %d models.',
            $output,
            is_countable($manifest['repositories']) ? count($manifest['repositories']) : 0,
            is_countable($manifest['models']) ? count($manifest['models']) : 0,
        ));

        foreach ($exporter->issues() as $issue) {
            $this->warn("Not exported: {$issue['part']} of ".($issue['repository'] ?? 'the app').": {$issue['message']}");
        }

        $this->line('Next: give this file to `restify:import` in the Rust application (see the restify-migrate skill of the laravel-restify crate).');

        return self::SUCCESS;
    }

    private function path(string $option, string $default): string
    {
        $value = $this->option($option);

        return is_string($value) && $value !== '' ? $value : $default;
    }
}
