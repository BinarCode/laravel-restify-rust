<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Http\Middleware\RefuseLockedRequests;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Label;

/**
 * A public repository: its list, show and getters are served without `auth:sanctum`. It also has a repository
 * middleware.
 */
class LabelRepository extends Repository
{
    public static string $model = Label::class;

    public static bool|array $public = true;

    // Kept out of the global search, which the `global-search` scenario records for the blog's own repositories.
    public static bool $globallySearchable = false;

    public static array $middleware = [
        RefuseLockedRequests::class,
    ];

    public function fields(RestifyRequest $request): array
    {
        return [
            field('name')->rules('required', 'string', 'max:50'),
        ];
    }
}
