<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Getters;

use Binaryk\LaravelRestify\Getters\Getter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

/**
 * An index getter: counts posts.
 */
class PostStatsGetter extends Getter
{
    public static $uriKey = 'stats';

    public function handle(Request $request): JsonResponse
    {
        return response()->json([
            'data' => [
                'total' => Post::query()->count(),
                'published' => Post::query()->whereNotNull('published_at')->count(),
                'votes' => (int) Post::query()->sum('votes'),
            ],
        ]);
    }
}
