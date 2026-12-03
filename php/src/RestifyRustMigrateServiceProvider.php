<?php

namespace BinarCode\RestifyRustMigrate;

use BinarCode\RestifyRustMigrate\Commands\ExportCommand;
use BinarCode\RestifyRustMigrate\Commands\RecordCommand;
use Illuminate\Support\ServiceProvider;

/**
 * Registers `restify:export` and `restify:record`. Laravel finds this provider through package discovery.
 */
class RestifyRustMigrateServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        if ($this->app->runningInConsole()) {
            $this->commands([
                ExportCommand::class,
                RecordCommand::class,
            ]);
        }
    }
}
