<?php

namespace BinarCode\RestifyRustMigrate;

use BinarCode\RestifyRustMigrate\Commands\ExportCommand;
use BinarCode\RestifyRustMigrate\Commands\RecordCommand;
use BinarCode\RestifyRustMigrate\Commands\RustInstallCommand;
use Illuminate\Support\ServiceProvider;

/**
 * Registers `restify:export`, `restify:record` and `restify:rust-install`. Laravel finds this provider through package discovery.
 */
class RestifyRustMigrateServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        if ($this->app->runningInConsole()) {
            $this->commands([
                ExportCommand::class,
                RecordCommand::class,
                RustInstallCommand::class,
            ]);
        }
    }
}
