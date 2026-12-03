<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\MatchFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Relations\Relation;

/**
 * A match that is not a column: `?popular=true` keeps the posts with at least 20 votes, `?popular=false` and
 * `?-popular=true` the others.
 */
class PopularMatchFilter extends MatchFilter
{
    public function filter(RestifyRequest $request, Builder|Relation $query, $value)
    {
        $popular = ($value !== 'false') !== $this->negation;

        $query->where('votes', $popular ? '>=' : '<', 20);

        return $query;
    }
}
