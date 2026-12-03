<?php

namespace BinarCode\RestifyRustMigrate\Tests\Fixtures\Export;

use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Illuminate\Validation\Rule;
use LogicException;

/**
 * A repository whose every closure throws, for the tests of `restify:export`: the export must quote them, never call
 * them. Its store field list cannot be built without a user, which the export must report as an issue.
 */
class ExportProbeRepository extends Repository
{
    public static string $model = Post::class;

    public static $uriKey = 'export-probes';

    public function fields(RestifyRequest $request): array
    {
        return [
            field('title')
                ->rules('required', Rule::unique('posts', 'title'))
                ->canSee(fn () => throw new LogicException('canSee ran'))
                ->hideFromIndex(fn () => throw new LogicException('hideFromIndex ran'))
                ->default(fn () => throw new LogicException('default ran'))
                ->sortable(fn () => throw new LogicException('sortable ran'))
                ->matchable(fn () => throw new LogicException('matchable ran')),

            field('description')
                ->readonly(fn () => throw new LogicException('readonly ran'))
                ->value(fn () => throw new LogicException('value ran'))
                ->description('What the post is about.'),
        ];
    }

    public function fieldsForStore(RestifyRequest $request): array
    {
        return [
            field('user_id')->value($request->user()->id),
        ];
    }
}
