<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\SortableFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Comment;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Relations\Relation;

/**
 * A sort that is not a column: `?sort=comments_count` orders the posts by how many comments they have.
 */
class CommentsCountSort extends SortableFilter
{
    public ?string $column = 'comments_count';

    public function filter(RestifyRequest $request, Builder|Relation $query, $value)
    {
        $query->orderBy(
            Comment::query()->selectRaw('count(*)')->whereColumn('comments.post_id', 'posts.id'),
            $value,
        );

        return $query;
    }
}
