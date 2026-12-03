<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;

/**
 * The posts again, served under their own prefix, `/api/v1/bulletins`, in place of `/api/restify/bulletins`.
 */
class BulletinRepository extends Repository
{
    public static string $model = Post::class;

    public static $uriKey = 'bulletins';

    public static $prefix = 'api/v1';

    // A repository with its own prefix makes PHP's global search answer 403, so this one stays out of it.
    public static bool $globallySearchable = false;

    public function fields(RestifyRequest $request): array
    {
        return [
            field('title')->rules('required', 'string', 'max:255'),
            field('body')->rules('nullable', 'string'),
        ];
    }
}
