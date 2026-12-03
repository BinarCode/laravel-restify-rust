<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\TimestampFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Illuminate\Http\Request;

/**
 * A timestamp filter with a custom key and a placeholder: posts published after a day.
 */
class PublishedAfterFilter extends TimestampFilter
{
    public static $uriKey = 'published-after';

    public string $placeholder = 'YYYY-MM-DD';

    public function filter(RestifyRequest $request, $query, $value)
    {
        $query->whereDate('published_at', '>', $value);
    }

    public function rules(Request $request): array
    {
        return [];
    }
}
