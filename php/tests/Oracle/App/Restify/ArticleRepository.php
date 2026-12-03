<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Contracts\RestifySearchable;
use Binaryk\LaravelRestify\Fields\BelongsTo;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\AuthorsFilter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\CommentsCountSort;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\FeaturedFilter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\PopularMatchFilter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\PublishedAfterFilter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\StatusFilter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters\VotesFilter;

/**
 * A second repository over the posts, for the advanced filters, the custom match and sort, the author's name as a
 * search and a sort, and grouping. It stays out of the global search.
 */
class ArticleRepository extends Repository
{
    public static string $model = Post::class;

    public static $uriKey = 'articles';

    public static bool $globallySearchable = false;

    public static array $search = [
        'title',
    ];

    public static array $match = [
        'votes' => RestifySearchable::MATCH_INTEGER,
    ];

    public static array $groupBy = [
        'id',
        'user_id',
    ];

    public static function matches(): array
    {
        return [
            'votes' => RestifySearchable::MATCH_INTEGER,
            'popular' => PopularMatchFilter::make(),
        ];
    }

    public static function sorts(): array
    {
        return [
            'title',
            'votes',
            'comments_count' => CommentsCountSort::make(),
        ];
    }

    public static function related(): array
    {
        return [
            'user' => BelongsTo::make('user', UserRepository::class)->searchable('name')->sortable('name'),
        ];
    }

    public function fields(RestifyRequest $request): array
    {
        return [
            field('title'),

            field('votes'),

            field('user_id'),
        ];
    }

    public function filters(RestifyRequest $request): array
    {
        return [
            FeaturedFilter::new(),
            StatusFilter::new(),
            PublishedAfterFilter::new(),
            AuthorsFilter::new()->canSee(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin()),
            VotesFilter::new(),
        ];
    }
}
